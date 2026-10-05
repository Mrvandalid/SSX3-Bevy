# SSX 3 (PS2) → Bevy: project plan

## Contents
1. Goal, and where the game's code comes in
2. What we have (verified 2026-10-04)
3. Strategy
4. Phases
5. Ghidra MCP: status and use
6. Repository layout
7. Risks
8. Running it autonomously

## 1. Goal, and where the game's code comes in

Goal: SSX 3 running as a native Bevy (Rust) game.

**Changed 2026-10-04:** game logic may now be transcribed from the executable (§5). The project started as a no-decompilation port, and that is still how most of it works: formats from data and loaders, feel tuned against PCSX2. Where the original's behaviour is decided in code (which animation plays when, trick rules, scoring, AI), reading that code and rewriting it in Rust is allowed. That's quicker and more faithful than guessing from the outside.

There are only three ways to get a PS2 game "running" somewhere else. One of them is a real port:

| Path | What it is | Effort | Verdict |
|---|---|---|---|
| A. Emulator inside Bevy | Host a PS2 emulator core (a libretro PCSX2 core) in a Bevy app and draw its framebuffer to a texture | Weeks | Runs the real game, but it's emulation in a Bevy window, not a port. Bevy adds nothing. |
| B. Static recompilation | Translate the MIPS R5900 code mechanically to C/Rust (e.g. PS2Recomp) | Very large | Not decompilation, but you must still write a runtime for the GS, VU0/VU1, DMA and IOP, which is most of an emulator. PS2 recomp tooling is immature. |
| **C. Asset-driven reimplementation** | Extract the original data (mountain, riders, textures, audio) and rewrite the gameplay in Bevy, tuned against the original running in PCSX2, reading the game's code where it decides behaviour | Months | **The actual port.** |

**Recommendation: Path C.** The data is reused as-is. Game logic is rebuilt from the executable where that's the clearest source (Ghidra, §5) and by observation elsewhere. The board physics so far was matched by measurement (memory watching, video comparison), and measurement stays the check on anything transcribed.

Path A is worth one evening only if you want a literal "it runs in Bevy" demo; it doesn't feed the port.

## 2. What we have (verified 2026-10-04)

**Two builds:**
- `PS2_ISO_Alpha/`: *Review Only Alpha 2*, 8 Sep 2003. Plain ISO9660 `.bin` (2048-byte sectors), 2.9 GB. Pre-release; data may differ from retail.
- `PS2_ISO_Release/SSX3/`: retail, as a split RAR (`.rar` + `.r00`–`.r49`, ~2.5 GB). SFV verified and extracted 2026-10-04 to `PS2_ISO_Release/extracted/SSX 3.iso` (3.3 GB). **This is the European PAL release**: boot file `SLES_516.97` (3.9 MB, entry `0x00100008`), `VMODE=PAL`, not the US `SLUS_207.72`. Community addresses for NTSC-U won't line up with it, and PAL games may run at 50 Hz, which matters when timing physics. The ELF is copied to `ghidra/SLES_516.97` for import.

**Use retail PAL (`SLES_516.97`) as the target, since it's the disc we have.** Keep the alpha for comparison. Two consequences:
- File formats are almost certainly the same across regions, so community format notes still apply to Phases 1–3.
- RAM addresses, cheat codes and memory maps from the community refer to NTSC-U `SLUS_207.72` and will be shifted on PAL. For Phase 4 they're hints to re-find by RAM search, not addresses to trust. Timing is measured in seconds, never in frames, because PAL may run at 50 Hz.

**Assets under `DATA/`** (retail, listed 2026-10-04; full list in `docs/formats/retail-listing.txt`, status per format in `docs/formats/_known.md`):

| Folder | Formats | Size | Contents |
|---|---|---|---|
| `WORLDS` | one `BAM.BIG` (`.ssb`, `.psm`, `.phm`, `.sdb`), `IRR.DAT` | 108 MB | the whole mountain as one world |
| `CHAR` | `.BIG` (`.ssh`, `.mpf`, `.afl`), `BOLTPS2.DAT` | 208 MB | rider textures per character, models, animation, store data |
| `AUDIO` | `.BIG` (`SCHl` streams, `BNKl` banks, `.mpf`/`.mus` music), `.BNK` | 2.0 GB | music, speech in four languages, SFX |
| `MOVIES` | `.MPC` | 554 MB | EA-wrapped MPEG-2 video; no `.ASF` on retail |
| `SCRIPTS`, `MISSIONS`, `CONFIG` | `.BIG`, `.INF`, `.MAP`, `.ADB` | 17 MB | scripts (nested BIGs), plain-text config |
| `UI`, `FONTS`, `TEXTURES` | `.LUI`, `.SSH`, `.SFN`, `.BIG` | 10 MB | menus, shape textures, fonts |
| `LOCALE` | `.LOC` | 1.6 MB | strings, 5 groups × 4 languages |
| `MODULES`, `BE` | `.IRX`, `.IMG`, `.DBL` | 1.2 MB | IOP modules and system data; not needed for the port |

**Tools:** Rust/cargo present (Bevy 0.19 is already in the cargo cache); Python 3.14 (`py`); Ghidra 12.1.4 at `D:\_Other\Ghidra\ghidra_12.1.4_PUBLIC` with `SLES_516.97` imported and the MCP connected (§5). Git and the Cargo workspace are set up. vgmstream (`D:\_Other\Vgmstream\vgmstream-cli.exe`) and ffmpeg (winget, on PATH) are installed. **Missing:** PCSX2 (and a PS2 BIOS dumped from your own console, which it needs).

## 3. Strategy

Three tracks, in order of dependency:

1. **Formats (Rust, no Bevy).** Crate `ssx3-formats`: parse every file type, with tests against real files. Hex editor + pattern files, community notes, and comparing similar files are the tools; a loader in Ghidra when they run out.
2. **Observation (PCSX2) and the code (Ghidra).** Debugger memory view, RAM search (as cheat-finders do) for the player's position, velocity, boost, trick state; frame-by-frame video. This gives the numbers that gameplay is tuned to. The game's own logic, read in Ghidra, gives the rules (state machines, tables, formulas); RAM confirms them.
3. **Game (Bevy).** Native ECS systems: idiomatic Rust, a fixed-timestep schedule, original data loaded through custom `AssetLoader`s.

**Legal hygiene:** the repo holds code and format notes only. No assets, no ISO, no extracted files. The player supplies their own disc; the extractor reads it.

## 4. Phases

Each phase has an exit criterion; don't start the next before it's met.

### Phase 0: Environment (1–3 days)
- ~~Verify the retail RAR against the `.sfv` and extract it to an `.iso` outside OneDrive.~~ Done 2026-10-04.
- ~~Import the ELF into Ghidra and connect the MCP.~~ Done 2026-10-04.
- **Human step:** install PCSX2 (nightly, which has the debugger), add a BIOS dumped from your own PS2, and boot retail. Record reference video of one race per peak. An agent can't do this step, and nothing in Phases 1–3 waits for it.
- ~~Install git, `git init`, `.gitignore`.~~ Done 2026-10-04.
- ~~Survey the SSX modding community into `docs/formats/_known.md`.~~ Done 2026-10-04. GlitcherOG's SSX-Library (GPL-3.0) documents nearly every SSX 3 format, including the world and models; we read it for layouts and never copy its code.
- ~~Set up the Cargo workspace (§6), with versions pinned (Bevy 0.19).~~ Done 2026-10-04.
- **Exit met 2026-10-04**, apart from the PCSX2 human step, which Phase 4 needs.

### Phase 1: Extraction (2–4 weeks)
Tests that need real data read the ISO path from `SSX3_ISO` and skip, not fail, when it's unset, so the repo stays asset-free and CI-safe. Small fixtures are synthetic (built in the test), never cut from the disc.

1. ~~ISO9660 reader → file listing~~ Done; listing in `docs/formats/retail-listing.txt`, alpha table in §2 replaced.
2. ~~`.BIG` archives and RefPack~~ Done; all 31 archives, nested ones too.
3. ~~`.SSH` textures → PNG~~ Done; 10,558 images, with swizzle and palette order verified visually.
4. ~~`.LOC` → JSON, `.SFN` → PNG + JSON~~ Done. `.INF`/`.MAP` are already plain text. `.ADB`/`.ADL` (3 KB, binary) are deferred as unknown.
5. ~~Audio/video~~ Done: speech files are split into one stream per line, then `ssx3-extract audio` runs vgmstream and ffmpeg. That gives 27,152 WAVs (about 24 h) and 14 movies, with no decoder of our own needed (`docs/formats/ea-audio.md`).
- **Exit met 2026-10-04:** `ssx3-extract extract <iso> <out>` dumps all textures and strings (10,120 files, 10,562 PNGs, 24 JSON files, no failures, 40 s), and `ssx3-extract audio <out>` converts all audio and video.

### Phase 2: The mountain (4–8 weeks, the hardest format work)
- World meshes (likely VIF/strip packets), materials, vertex colours, UVs.
- Race-line splines, collision data, object instances (rails, trees, signs, gates).
- Output: glTF per section plus a JSON for splines/collision/instances.
- Approach without code reading: find float triplets that plot as terrain, compare files of neighbouring sections, use PCSX2's GS dump viewer to see what reaches the GPU.
- **Exit:** a Bevy fly-camera over one full peak, race lines drawn as gizmos.

**Progress 2026-10-04** (spec: `docs/formats/world.md`):
- ~~Container, terrain patches, textures, lightmaps and splines~~ Parsed and checked against the disc. Patches are power-basis bicubics; 4-bit world textures needed a GS memory emulator (`gs.rs`).
- ~~Viewer~~ `ssx3-game` loads `bam.ssb` directly, with no glTF step: textured, lightmapped terrain for the whole mountain (30,644 patches, 1.5 M vertices, 5 s to load), splines as gizmos, a fly camera, and `--tracks`, `--follow` and `--screenshot`. **The exit criterion is met:** race lines come from the AI-path blocks (kind 14) and are drawn thick in red, with AI lines (yellow) and other splines as separate layers.
- ~~Models and instances~~ Done: all 41,113 instances of 10,644 models (rocks, cliffs, trees, signs, jumps) fill the holes around the course corridors; the whole world loads in 7.4 s. Model lighting (instance tails) is still a stand-in.
- Open: collision, the real lightmap channel combination, location names, and glTF export if it's still wanted for Blender.

### Phase 3: Riders (3–6 weeks)
- Skeletons, skinned meshes, outfits, boards, animation clips → Bevy `AnimationGraph`.
- **Exit:** a rider stands on the mountain and plays every clip.

**Progress 2026-10-04** (spec: `docs/formats/rider.md`): part models, skeleton and skin weights decoded; every vertex on the disc resolves to bones. The animation format (`.afl`) was worked out by reading the game's decoder in Ghidra, and all 497 clips of `basic.afl` decode. `--rider arielle --clip N` puts a skinned, textured, animated rider on the mountain; Left/Right step through every clip. **The exit criterion is met**, driving joint transforms directly rather than through Bevy's `AnimationGraph`, which can come with Phase 4's blending. Open: clip names (hashes only), outfit data (`BOLTPS2.DAT`), accessories and hair, the board, rider lighting.

### Phase 4: Riding (2–4 months, the heart of the port)
Build in this order, each tuned against PCSX2:
1. **Board physics:** ground snap, slope acceleration, carving, jumping, air, landing, wall/object collision. Use `avian` for collision queries only; the movement integration is custom so it can be tuned to match.
2. **Controls and camera.**
3. **Tricks:** grabs, spins, flips, rails, Ubers, scoring, boost meter.
4. **Race:** checkpoints, positions, finish, respawn onto the race line.
5. **AI:** riders following the splines, with rubber-banding.
- **Tuning method:** find the player struct in RAM with PCSX2's memory search; log speed, height and boost per frame for a reference run; log the same in Bevy; compare the curves. Match top speed, acceleration on standard slopes, jump height, air time, spin rate.
- **Exit:** one race on one peak against AI, and side-by-side video feels the same.

**Progress 2026-10-04** (tuning: `docs/tuning/board.md`):
- ~~Collision~~ Decoded (`docs/formats/world.md` §9): model hulls are placed through the instance they're named after; terrain collides with the patches themselves. Trigger volumes and reset planes are told apart from solid hulls by name; no data flag for it turned up.
- ~~Physics core~~ New crate `ssx3-ride` (no Bevy, covered by `cargo test`): a grid-binned triangle soup with ray and sphere queries, a board integrator (gravity, friction, drag, carving, ollie with charge, launches off lips, landing, walls) with every constant in `Tuning`, and a race-line autopilot (the base for AI). Collision queries are our own rather than `avian`: they're narrow (one ray, one sphere per step), deterministic, and testable without building Bevy.
- ~~Course check~~ `ride-sim` autopilots any course and reports resets and where time goes; 8 of the 11 courses finish, the other three stall at gap jumps. A disc test keeps locations 6 and 8 finishing.
- ~~Ride mode~~ `ssx3-game --ride <location>`: 60 Hz fixed step, keyboard and gamepad, chase camera, speed readout, `--auto`, and `--ride-log` writing the same CSV as `ride-sim` for comparing curves with PCSX2. The rider stands on a stand-in board in clip 149, found by scoring every clip for feet planted on a board (`docs/formats/rider.md` §6).
- ~~Measurement~~ PINE enabled; `ssx3-probe` reads the rider's state from RAM every 60 Hz logic tick and drives the game through a keyboard input profile. Measured: asymmetric air gravity (852 up, 1,902 down), the slope pull and drag, a ground speed cap of 22.1 m/s and an absolute one of 33.3 m/s, the start push, braking, turn rates, the ollie kick; no tuck, no air spin from the stick (`docs/tuning/board.md`). All 11 courses now finish under the autopilot.
- ~~Second measurement session~~ Boost (Circle: +700 cm/s², lifts the ground cap), the tap ollie (340 cm/s), carving and landing losses.
- ~~Race (step 4, first cut)~~ The race-line blocks hold six start slots and checkpoints, and a type-0 event marks the finish (`docs/formats/world.md` §7); races start on the grid. `ssx3_ride::race`: countdown, start push, standings, finish times, resets.
- ~~AI (step 5, first cut)~~ AI riders follow the race line in lanes and rubber-band to the player (brake far ahead, boost behind). `ride-sim --race` on Snow Jam: winner 2:57.25, field within 2.1 s (the game's record is 2:57). `ssx3-game --ride 8` is now a race against five AI riders.
- ~~Tricks (step 3, first cut)~~ Measured that spins don't turn the physics; `ssx3_ride::trick` spins the drawn rider, scores grabs and half-turns at clean landings, wipes out sideways landings, and fills the meter that the player's boost drains (values guessed). Real boards and bindings replace the stand-in; Mac's outfit is fixed.
- ~~Trick controls~~ As in the original: spins and flips prepared with the D-pad (separate from the steering stick) in the crouch and held in the air, the four shoulder buttons grab (combinations count), Circle tweaks, an Uber at full meter that needs big air, and the rider settling on to a clean landing when let go. Flips are drawn; all values still guesses.
- ~~Rails~~ The 2,201 rail splines are told by name (`docs/formats/world.md` §6) and sit just above what holds them. `ssx3_ride::rail` samples them; a falling board catches one (or rides on to one rising out of the snow), grinds it under the slope pull, leaves at the end or ollies off, and scores rail time. Values guessed (`docs/tuning/board.md` §6). Location 45, stalled since races started from the grid, finishes again: its race line grinds a bridge rail over a gap. A disc test keeps all 11 courses finishing.
- ~~AI boost~~ The AI grabs on big air and scores rails, and its catch-up boost spends its meter (`docs/tuning/board.md` §5).
- ~~Viewer fixes~~ Helper geometry (reset planes, trigger volumes, effect emitters: textures 17 and 137) is no longer drawn; 100 terrain textures with soft alpha were being masked away, leaving holes where jumps are (the collision had them); cable cars run along their cables (speed guessed). Material flags decoded (alpha test, alpha blend, environment map): models take their alpha mode from them, which restores the groomers.
- ~~Animation snaps~~ The rotation encoding is a full circle over 0–4 (the earlier reading flipped only the sine over 2–4): 750 instant 120–150° snaps in 279 clips are gone, the riding clip's arm among them. The upper-body fit against RAM should be redone with it.
- ~~Riding animations~~ The game's anim id → clip chain read from the code and RAM (`docs/formats/rider.md` §9): riders play its riding, carving, crouch and air clips, crossfaded with its blend times. Tricks, landings and rails next.
- ~~Rider pose, transcribed~~ The game's rotation decode (a parabolic sine, from the blender's VU code) fixes the riders' forward lean. Its pose pipeline is in the port: the lean tilt, the board bones from the clip aligned to the ground, and the leg IK to setup targets. The lean is kept as the game keeps it (`ssx3_ride::lean`: aimed at the stick, smoothed per step, a trailing animation lean), and riding plays anim 5 as the game does: a five-clip lean blend (`docs/code/anim.md`, *Update kinds*). The code catalogue is in `docs/code/`.
- ~~Board physics, transcribed~~ The ground step's forces and turn, the speed cap and the flight are the game's (`docs/code/physics.md`), with its 19 surface records and speed curves read from memory (`ssx3_ride::surface`). They agree with the earlier measurements (the snow cap, the full-lock turn and the board's angle in it, gravity in the air) and add what measurement missed: the air's horizontal drag (1/300 a tick, then confirmed in the race log), powder and other surfaces, the brake's ramp, the crouch's push. All 11 courses still finish; some jumps on the stand-in race line now fall short, so the course test allows more resets.
- ~~The game's AI~~ AI riders follow the location's AI paths as the game's AI does (`docs/code/ai.md`): path choice, a target 796 cm ahead, the game's steering, tuck and boost, speed events, and jump events (the speed to approach at, where to crouch, the trick to prepare). The board's speed cap, boost, landing, rails and ollie are the game's too (`docs/code/physics.md`). Snow Jam's six-rider race is won in 2:59 against the game's record of 2:57; resets on the hardest courses fell (24: 10 → 2, 32: 27 → 16).
- ~~Tricks~~ Scored as the game scores them (`docs/code/tricks.md`): the 15 grabs by button combination with their points, rates, names and tweaks, Ubers, rotation counted as it turns, milestones, rails by length, the meter gaining the points / 10,000, the repeat penalty. The control map (`DATA/CONFIG/INPUT.MAP`) settled the controls: Square boosts and tweaks, the stick forward tucks.
- ~~Spins, flips and grabs~~ The air state transcribed (`docs/code/tricks.md`): spins by half turns and flips by whole ones, extended while held, finished when let go, the stick's adjustment, the crouch's prewind; grabs follow the game's state machine on their anims' markers (the trick starts as the hands reach the board), so a grab held into the landing is a wipeout, as is landing upside down; the landing turns the board by the spin and landing backwards rides switch (friction × 1.115, cap × 0.98). Riders play each grab's start, tweak and Uber clips. The AI holds its spin and flip while another step fits the air (`ai_air`); Snow Jam's race is unchanged at 2:59.
- ~~Air anims~~ The air state's anims transcribed (`docs/code/tricks.md`): the crouch leans with the prewind, the takeoff and each spin play their start by direction, hold, and finish timed to the rotation; the stick tilts the rider (a scrubbed pose under a loop); the idle and the anim before the landing. The board predicts its landing at the takeoff, which the AI's spins and grabs use too.
- ~~Riding switch, mirrored~~ The bone record's mirror partner, table and scale read (`docs/formats/rider.md` §3, §6): riding switch plays every clip mirrored as the game's blender does, so the rider looks and leans toward the new direction. `--anim <rider> --mirror` (or M) shows it.
- ~~Goofy riders~~ Each character's stance from its profile record (`docs/code/rider.md`, `+0x324`): Moby, Arielle, Elise and Psymon ride goofy, drawn turned round on the board with their clips mirrored, the carve, brake and air anims on the mirrored side; riding switch toggles the same flag.
- ~~Grab overlays~~ The blender's layering read (`docs/code/anim.md`): a higher layer covers the lower by its weight. Six grabs lay a loop over their held pose, and over a tweak or Uber, fading in and out as the game's do.
- ~~Trick levels~~ The meter and trick level transcribed (`docs/code/tricks.md`): a full meter starts the level's 20 s timer, Ubers only while it runs, each Uber landed raises the level, level 10 holds the meter full for a minute; every character has its own Uber per grab and level (Nosegrab and Tailgrab have eleven). The HUD shows the level.
- ~~Names and combos~~ Tricks are named as the game names them (its descriptor and words: "FS 540 Method", "Late Back Flip", "Mc Twist", "To Fakie"), the 24 named combinations (the soundtrack's artists) pay their bonus, a rotation started late is a late trick, and tricks landed within 1.5 s of each other make a combo whose pot pays when it ends.
- ~~Ground spin~~ A landing in mid-spin carries the spin onto the ground, as the air state's exit and the ground step do (`docs/code/physics.md` step 10): the board turns on without grip to its next line-up with the travel. Snow Jam's race: winner 2:57.9 (the record is 2:57), the field within 3.2 s.
- ~~Anim follow-ups, landings~~ The anim records' end behaviours read (`docs/code/anim.md`): the takeoff and finishes give way to the air idle, spin starts to their turning loops, grabs back to the idle (so a rider can spin again after one). The landing anims (soft, medium, hard, spinning) and the riding flourish play as the game picks them, and landing pitched more than about 46° off a whole flip crashes (`air_touchdown`).
- ~~Wipeouts~~ The crash read and transcribed (`docs/code/crash.md`, `ssx3_ride::crash`): the crash anim chosen by how the rider meets the ground or a wall (hard wall hits crash too), the crash state's phases (the crash anim, tumbling in the air and along the ground, getting up, lying still and back to the course), the tumble's physics, the recover meter the jump button fills (the AI never taps it), the meter's −0.25 and +0.1; the game crate plays the crash, tumble and get-up clips.
- ~~Rails from the code (the catch and the step)~~ `docs/code/rails.md`: the board's reach for a rail (a capsule that grows after touching down), the speed rules at the catch, the grind stance (50-50 either way, boardslides), the rail step (the velocity turned on to the rail, gravity and boost along it, the rider drawn up to it, the drift across it that the balance holds, the tilt), falling off, the AI's balance; the game crate plays the catch and grind anims and turns the model across the rail for boardslides. Rail spins (quarter turns of the grind stance; the AI spins into a boardslide), the rail's own score and name ("50/50 Rail", "BS Rail 180", "Bonk") and the "Rail To" / "To Rail" words followed. Board presses followed (`docs/code/presses.md`): the right stick presses the nose or tail on the snow or a rail, pivots round to the other end (butters), lets go, ollies out with a full kick, and crashes when held fully pressed for over a second; scored and named ("Nose Press", "Tail Slide", "Nose Butter the Muffin", "Like Butter"). Uber grinds followed (state 0xC: Handstand, Edge Grind, Butt Stand, Foot Surf on a rail with the trick level's timer running). Next: stalls and handplants.
- ~~The AI's skills, grabs and rubber band~~ (`docs/code/ai.md`): each AI's skill preset by grid slot (100 down to 14: the weakest never tucks), its grab choice (a timed grab, tweak or Uber, let go in time) or, on a sloppy jump, a random grab held to the landing; spins and flips on unplanned air; the cruise's boost with a full meter; the rubber band slowing an AI more than 500 m ahead of the player.
- ~~Riders against riders~~ `docs/code/rivals.md`: bodies bump (a knock split by mass, boost making a rider eleven times heavier), the shoulder buttons punch on the snow (a tap, or held to wind up) and block, knocks wobble a rider or, beyond 600 cm/s, crash it; the AI picks a rival to chase (AI riders only) or take revenge on (whoever hit it), the event's rival character punches everyone, and the AI blocks the player's punches a quarter of the time.
- ~~The spring~~ The ground step's spring, probe and leave rule replace the port's ground following (`docs/code/physics.md` steps 2–12), and patches collide as the game's 9 × 9 grid of flat triangles (`patch_segment_hit`): the board bounces on the spring as the RAM shows, and flies off lips the old glue held.
- ~~The start~~ The gate read (state 6, `docs/code/physics.md`): riders rock on the stick at the gate, push off at 555.6 cm/s; below 51 km/h along the race line the board is pushed toward it (the measured "start push" was that, misread as a minimum in `ground_push`).
- ~~Handplants~~ State 0xB read (`docs/code/stalls.md`): Circle held near a stall spot ahead (the half-pipe lips and handplant spots, by name) carries the rider there on the game's timed arc; held, a Handplant balanced on the stick, scored by the second; let go, a Handspring; then the drop. F, East or A in the viewer.
- ~~The wall turn~~ Off a quarter pipe the rider turns round in the air to come down facing the landing, as the game's air state does (`docs/code/tricks.md`). The late spin's button is never bound in the control map, so it stays out.
- ~~The fall state and surface 0x12~~ Off a lip without a jump the rider is in the fall state until its lean, crouch and brake ease off, then the air state's tricks (`docs/code/tricks.md`); riding on surface 0x12 crashes (anim 0x168, `docs/code/crash.md`). Course 42's race (ice blocks and rock walls) grew slow with these changes until the skating push followed each AI rider's own path and the AI's own reset (`ai_wants_reset`) came in; it finishes in about 4:00 again.
- ~~The chase camera~~ The game's chase algorithms read (`docs/code/camera.md`): the camera follows the hips at the game's distance and height (longer and lower with speed), along a filtered travel direction, with the game's field of view, a stopped camera when slow, the rail pull and the ground clearance; V picks Mid (the default), Far or Near. The controller's stack and blend, SPOKE for handplants, and the six camera triggers live in play (the rest are replay cameras) followed; the field of view corrected (the game's is the horizontal half-angle); the takeoff and landing bumps and the quarter-pipe pivot.
- ~~The reset~~ State 9 read (`docs/code/rider.md`): a crash that ends lying still, a reset hull, the reset button and the AI's own reset hold the rider still behind a fade for 41 ticks, place it half way 2 m above its path facing along it at 833 cm/s, bank the sequence, end the combo and take a tenth of the meter (seven tenths by request), then it falls; the camera resets as it's placed.
- ~~The finish~~ State 10 read (`docs/code/rider.md`): past the line a rider brakes to a stop (0.97 a tick with the brake on flat ground, 0.93 settling), turning round first if riding backwards, and stands; its sequence is banked. The landing predictor is the game's too (`docs/code/physics.md`): searched a stretch at a time, so the AI's fall plans see the game's time left.
- ~~Touchdown, walls, the AI at the gate and pressing~~ The riding air step lands by the game's contact test (`air_touchdown`/`air_contact`: no slope limit, no landing lock), walls answer as the game's body collision does (pushed out 1.1 × the depth, a bounce of max(5%, 27.8 cm/s)), resets put the rider on its own path (`rider_path_update`), and the AI rocks at the gate and holds presses as its controls do (`docs/code/ai.md`). Still the port's: one body sphere for the game's ten (the physics has no pose), and its safety-net resets.
- ~~Reactions~~ `rider_reaction` ported (`docs/code/rails.md`, `ssx3_ride::reaction`): the player's landings with an Uber or 3,000 points, a filled meter, the trick level running out, getting up and the finish ask for a gesture, which plays on layer 1 over the upper body (the bone mask `Rider+0x8C8`) when the body allows; the cheers and shrugs drawn at random from the game's variants.
- ~~The race's end~~ Read (`docs/code/race.md`): the race is over when the player finishes; riders still racing get the game's projected times (the distance left at their average speed, or at (30 − grid slot) cm a tick), shown as the results. An event's heats (the first three go through, else the heat again) are read for Phase 5; only the player's "through" flag is set, so AI riders shrug at the finish.
- ~~World scripts~~ Found and running (`docs/code/scripts.md`, `ssx3-script`): the mountain's live objects are made by EA's Luno VM from bytecode in the world (ssb kind 16), transcribed with its 43 opcodes; instances within 150 m run their activation scripts, the race fires the start lights and gate handlers, and the natives so far play model object animation (930 animated objects), run instances along splines (the cable cars: six on Snow Jam's line at 35 km/h, replacing a guess), scroll textures and answer the game-mode tests. Contact: each instance collides as its script entry says (a model's shared hull, or its own mesh; solid or touch only per object, replacing the name-based guess, and with the instance scale at `+0x84` that half the instances carry), touches raise event 2 (triggers start animations and rockets; 50 breakables on Snow Jam shatter, MeshAnim), and what the scripts hide stops colliding and drawing; what they move collides where it is, rails they attach (RailModifier) move with their objects and carry the rider, and the log teeters tip under a rider's weight. Debounce, the touch delays and the small natives (current instance, unhide, has-object) follow the game. Collectables fly to the player who touches them (the magnet), and flags wave in the peak's wind. Particle emitters (evaluated as the VU1 microprogram does: drag, trails, the sliding window of randoms; `docs/formats/vu.md` has the disassembler) and halos are drawn; the boost pads give speed and trick boosts (free boosting and a strong push; spins and flips twice as fast) and the reset planes reset through their scripts (native 27). The road flares (MultiParticles, natives 105 and 106: one emitter drawn at every post) are drawn. The crowds cheer (native 88: `crwd.ssh`'s flipbook on the stands' front rows) and flash. The one-way volumes between the courses push back riders going the wrong way (native 7), and the falling trees' rails come on when they fall (35). Searchlight glows and blimp ads follow their moving parents (native 18). Crash bags are knocked (native 15: a rigid body kicked by the rider, rolling on the slope through its sphere tree until it rests), and the SphereTree hulls are decoded, so riders meet and touch air gates, collectables and bags. Still to port: native 95 (an instance put back), the avalanches and crumbling debris (natives 93, 96: their paths are precomputed against the slope; playback and trigger not read), native 69 (modifier reset and step), and the remaining challenge-mode natives (47 goals; the group, 37 and 38, is ported: the collectables go in a race).
- Open: rail feel against PCSX2; outfit textures from `BOLTPS2.DAT` (the parts are done: riders wear their default outfit); rider stats beyond a race's (every stat is 1/11 in a race; career upgrades raise them).

### Phase 5: The game (months)
Front end and menus from `.LUI`, events from `SCRIPTS`/`MISSIONS`, progression and shop, music streaming and SFX, the radio DJ, saves, the open mountain mode.

## 5. Ghidra MCP: status and use

**Working, verified 2026-10-04:** `SLES_516.97` is loaded in project `ghidra/SSX3.gpr`; segment listing, current function (`entry` at `0x00100008`) and decompilation all answer through the MCP.

**Setup to keep:** the bridge is `D:\_Other\Ghidra\mcp\bridge_mcp_ghidra.py`, run with its own venv (`.venv`, `mcp<2`), registered in Claude Code at user scope as `ghidra`. The global Python has `mcp` 2.x, which renamed the `FastMCP` API the bridge uses, so don't point the registration at global `py`. Ghidra must be open with the program in the CodeBrowser whenever the MCP is used; the bridge only forwards to the plugin on `127.0.0.1:8080`.

**Where Ghidra fits:** reading a *loader* to learn a file layout is the fallback when hex work on a format stalls; its result is a format spec in `docs/formats/`. **Game logic may be transcribed** (since 2026-10-04): physics, animation selection and blending, tricks, scoring, AI. The rules for it:
- Rewrite it as idiomatic Rust in our own words and structure, with our names. Never paste decompiler output into the repo.
- Record where it came from: a doc comment or `docs/` note with the function's address (`SLES_516.97`, PAL 1.0) and what it does, so the next reader can check it.
- Constants and tables read from the code go into `Tuning`-style structs or data, documented like the measured ones, marked as read from the code.
- Measurement stays the check: where RAM or video can confirm a transcribed rule, do it.
- Decompile one function at a time, starting from strings, xrefs or a known address (token rules in AGENTS.md).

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

- **Feel.** Matching feel is iterative tuning, now helped by reading the code where it matters. Budget for it; it's where fan remakes succeed or fail.
- **World format.** Phase 2 is the biggest unknown. If no community tool covers it and hex work stalls, the loader in Ghidra is the fallback.
- **Scope.** A full SSX 3 (three peaks, the open mountain, events, progression, audio) is a multi-month to multi-year hobby project. A single playable peak is the realistic first milestone.
- **Licensing.** EA owns SSX. Distribute code and docs only, never assets or binaries. Logic transcribed from the executable is more clearly derived from EA's code than measured behaviour is; keep that in mind before publishing the repo.

## 8. Running it autonomously

A long unattended agent run fits work with a test-checkable exit, and that's Phases 0–1 plus the start of Phase 2. It doesn't fit Phase 4, where the exit is "feels the same" and needs PCSX2 and a human.

**Scope for a first run:** the Phase 0 items an agent can do (workspace, `.gitignore`, community survey into `_known.md`), then Phase 1 in order. Stop at the Phase 1 exit, or earlier at the first format that neither community docs nor hex work can crack, and write up what was tried.

**Rules for the run:**
- Write only under `D:\Projects\Decomps\SSX3\` (the `crates/`, `docs/` and `extracted/` folders), apart from `cargo` and its caches. Read the ISOs; never modify them.
- No asset bytes in the repo or in test fixtures (§3, Phase 1).
- Ghidra per §5: loaders and game logic may be read; rewrite in our own words, record the source address, no decompiled code in the repo.
- Every format gets a spec in `docs/formats/` before or alongside its parser, citing the community source or the evidence (offsets, sample counts).
- `cargo test` and `cargo clippy` pass at every stopping point.
- Don't install system software (PCSX2, git): list it as a human step instead.
