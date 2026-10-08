# Visual effects: the riders' effects, snowfall, the sun and lens flares, screen effects

The effects area (`0x2DC000`–`0x2F8000`), first pass (PLAN.md Phase A, 2026-10-06), with the riders' effect steps that sit just below it (`0x2D4618`–`0x2DB1A0`, in the slides area). What the player sees that isn't the world or the riders' models: what each effect draws, when it starts and stops, what drives it and its numbers. The particle system the effects use (emitters, dynamic emitters, the VU1 program) is [scripts.md](scripts.md), *Particles*; the WorldPainter layers the effects read are [worldpainter.md](worldpainter.md); the renderer is [render.md](render.md).

## Where the effects run

| When | What | Where |
|---|---|---|
| Riders' tick phase 9 (`0x1218D0`) | the per-view effects step: the WorldPainter queries, the ground colour, the rider's light set | `fx_view_step` (below, *The view records*) |
| Phase 11 | eleven effect objects of each rider (table below) | `riders_tick` |
| Phase 12 (`0x120E88`) | the rider's attached emitters (`Rider+0x88C`), its outfit's emitters (`Rider+0x890`) | `fx_attached_emitters_step`, `fx_outfit_emitters_step` |
| The riders' draw (the riders' manager `+0x24`, `0x1291E0`; also `0x1119F8`) | the effects' draws, after the riders | below |
| Object group 2 | `SnowFall`, the screen splashes (the 0x1030-byte object) | *Snowfall*, *Screen splashes* |
| Group 3 | `VisualEffectsMan`, the screen transition (the 0x84-byte object), `cCutSceneTransitionMan` | *Screen effects* |
| Group 6 | `AIVisualEffectsMan`: the avalanches and slides ([scripts.md](scripts.md), *Slides*) | |
| The world's draw | `LensFX` (`GameModule+0x1C`, the type-8 objects): light glows, the sun, lens flares | *The sun, glows and lens flares* |
| The renderer, per instance | real-time lighting: each instance's light set | *Real-time lighting* |

**The effect objects live in the rider's state machine, not in the rider.** `riders_tick` steps them on `*(Rider+0x77C) + offset` (the machine, [physics.md](physics.md)), so [main.md](main.md)'s "`Rider+0x3B0` … `+0xD20`" are machine offsets. Each is a C++ object built with the machine (`rider_machine_construct` calls its constructor with 0, the old GCC flag that leaves the shared base alone) whose first word points at the rider: the rider is a virtual base of the machine's effect classes, and each constructor sets the rider's vtables at `Rider+0x6C0`, `+0x6D0`, `+0x6E8` to its own copies. Below, **C** is the rider (`effect+0x00`).

| Machine offset | Class (allocation tag) | Init | Step | Draw | What |
|---|---|---|---|---|---|
| `+0x3B0` | `cBoardWakeFX` | `0x2DC8B0` | `0x2DCDE0` | `0x2DD7E0` | the carve's wake ribbon |
| `+0x470` | "Board Spark Emitter" | `0x2DA0B8` | `0x2DA8F0` | `0x2DB1A0` | rail sparks, grind flashes, board dust |
| `+0x520` | `BoardTrailVertices` | `0x2E7F10` | `0x2E8660` | `0x2EA260` (all riders at once) | the board's track in the snow |
| `+0x610` | `cSpeedBoostStreamerFX` | `0x2E6048` | `0x2E63E0` | `0x2E7738` | boost ribbons from the hands |
| `+0x9C0` | — | `0x2EA808` | `0x2EAAF8` | `0x2EAEC0` | trick-boost glow and board ghosts |
| `+0xAD0` | `cAirStreamerFX` | `0x2EF0D8` | `0x2EF3F8` | `0x2EF678` | the board's ribbon in the air |
| `+0xAF0` | `cAngerFX` | `0x2D4618` | `0x2D4930` | `0x2D4D70` | an AI rider's anger at a player |
| `+0xB00` | — | `0x2E33A8` | `0x2E3700` | `0x2E3820` | the marker beam over a rider |
| `+0xB40` | `DynamicSprayEmitter` | `0x2DE1D0` | `0x2DF648` | `0x2E21F8` | snow spray, landing puffs, breath, falling clumps |
| `+0xC70` | — | `0x2F0BB0` | `0x2F0E78` | `0x2F1238` | the glow at a charging fist |
| `+0xD20` | — | `0x2F5F60` | `0x2F6240` | `0x2F6630` (empty) | a hidden button code (not visual) |

The riders' draw calls them in this order, each for every rider: the trails (one call), `+0xB00`, `+0xD20`, `+0x3B0`, `+0xAD0`, `+0x610`, `+0x9C0`, `+0x470`, `+0xAF0`, `+0xB40`, `+0xC70`. The destructors (`0x2DCAC8`, `0x2DEEF0`, `0x2E34F8`, `0x2E61E8`, `0x2E8118`, `0x2EA988`, `0x2EF258`, `0x2F0D10`, `0x2F60B0`, each in two vtables) are called by the rider's constructors and destructor (`0x108FA8`, `0x125EB8`, `0x142A50`). The 40-byte functions `0x2F77E0`–`0x2F78D0` are this-adjusting thunks from the rider's vtables to the effects' resets.

## Shared pieces

- **The random numbers** (gp+0xA24, `0x4A3494`): a float whose bits step as bits × 0x18FCD + 0xE9507C, the mantissa kept and the exponent forced to that of 1.0: a value in [1, 2). Every effect below that says "r" takes the next one minus 1. (The splashes and the snowboxes' set-up use the game's `rand`, `0x317518`, as well.)
- **Noise** (`fx_noise1d` `0x2D15D8`): a table of 161 floats at `0x4456B0` (a smooth curve within ±0.5, 0 at both ends), read at x × 160 with linear interpolation. `fx_noise_fractal(x, n)` (`0x2D1650`) sums n octaves (amplitude halving, frequency doubling) and adds the last octave once more (Ported: `ssx3_fx::ribbon::noise`; the entry is the truncated x × 160 mod 160.)
- **Textures**: the renderer's table at `gfx+0xF50` holds `data/textures/particle.ssh`'s textures in the order of the names at `0x488B20` (12 bytes each), so `gfx+0xF50 + 4k` is texture k. Those used here: 5 `spry`, 6 `impt`, 8 `sfal`, 14–21 `tmb1`–`tmb8`, 22 `sprk`, 25 `brth`, 43 `beam`, 45 `lens`, 46 `spec`, 47 `rim_`, 48 `glow`, 49 `pspc`, 51 `sun1`, 52 `sun2`, 53 `shal`, 54 `mhal`, 55 `btrl`, 56 `wake`, 57–61 `yrbn`, `orbn`, `rrbn`, `brbn`, `prbn`, 63 `strm`, 68 `gltr` (55–64 are `data/textures/effects.ssh`'s).
- **The ground colour**: each rider's view record (below) holds at `+0x28` an RGBA colour sampled from the lit ground under the rider (white by default). The wake, the dust, the trail and the spray take it × 2 (clamped to 1 where noted), so snow thrown up in shade is darker.
- **Surface records** ([physics.md](physics.md), 0xB0 bytes per surface type `C+0x438`): the effects read these words (index, offset; the values from a Snow Jam race's memory, `reference/ram`):

| Word | | Use |
|---|---|---|
| 18 (`+0x48`) | float | the wake's strength (no wake below 0.05; 1 on surfaces 0–3 and 13, 0.75 on 6, else 0) |
| 19 (`+0x4C`) | float | the wake's width scale (0.5, 0.78, 1, 1.05 on 0–3, 1.05 on 13, 0.5 on 5, 0.4 on 6, 0 on 4 and 8–12, else 1) |
| 20, 21 (`+0x50`, `+0x54`) | int, float | the side curtain on (spray emitter 7), its height |
| 22 (`+0x58`) | int | the powder plume (spray emitter 0) |
| 23 (`+0x5C`) | float | how long snow clumps build on the board (emitter 8) |
| 24, 25 (`+0x60`, `+0x64`) | int | landing puffs; big puffs and camera splashes (×0.4 on the carve's burst when 0) |
| 26 (`+0x68`) | float | how fast a puff request decays |
| 27 (`+0x6C`) | float | the light dust's chance (emitter 3) |
| 28, 29 (`+0x70`, `+0x74`) | float | the carve spray's chance per emitter (2 and 1) |
| 30–32 (`+0x78`–`+0x80`) | int, floats | the carve spray follows the wake; its velocity range |
| 33 (`+0x84`) | int | the wake also throws spray (surfaces 2, 3, 13) |
| 34, 35 (`+0x88`, `+0x8C`) | int | dust when grinding; sparks |

The rider fields the effects read, beyond [rider.md](rider.md) and [physics.md](physics.md): `C+0x1F0` the lean, `C+0x214` the brake, `C+0x208` the pitch, `C+0x274` an unidentified 0–1 value treated like the brake (a slide?), `C+0x2E8` a speed boost's time left, `C+0x2EC` a trick boost's time left, `C+0x2F0` the trick level's timer, `C+0x2F4` the trick level, `C+0x2FC` the boost, `C+0x320` the stance flag, `C+0x330` a board press, `C+0x350` the punch's power, `C+0x438` the surface type, `C+0x460` the ground hit, `C+0x780` the model (bone matrices at `+0x30`, a second table at `+0x34`), `C+0x89C` hips, `C+0x8A4` the board bone (`board_childg`), `C+0x8A8` head, `C+0x8B0`/`+0x8B8` the hands. `C+0x6C0`'s vtable: `+0x14` the velocity, `+0x3C` the view index, `+0x44` true for a human player.

## The board's wake (`cBoardWakeFX`, `+0x3B0`)

A fan of lines thrown off the board's edge while it carves (ported: [ssx3_fx::wake](../../crates/ssx3-fx/src/wake.rs), drawn by `ssx3-game`'s `ribbon.rs`). **Set-up** (`fx_wake_init`, `fx_wake_reset`): a ring of segments (0x70 bytes each, tag `WakeLines_cBoardWakeFX`, 0xE00 bytes: `+0x00` + 0x10 × i line i's fan vector, `+0x50` the first line's velocity, `+0x60` the spray, `+0x64` the age) and their vertices (0x30 bytes per line per segment, `WakeVerts_cBoardWakeFX`: (u, v, 1) as S, T and Q, R, G, B, A as words, the place); a player (`C+0x870` ≥ 0) gets 5 lines, 32 segments and a life of 1.25 s, an AI rider 4 lines, 22 segments, 0.8 s. Line i's v is 0.99 − i × 0.98 / (n − 1) for good, and its fan falls by 25.000002 × i / (n − 1) cm/s a tick (`+0x24` + 4i; the first pass read these as a scroll). The object: `+0x04` the count, `+0x08` the head (the newest; the live segments run from it), `+0x0C` the segments, `+0x10`–`+0x20` the lines' vertices, `+0x38` the noise's phase, `+0x3C` running, `+0x40` the segments laid, `+0x50` where the last was laid, `+0x60`, `+0x70`, `+0x80` the eased ground normal, carve side and board X, `+0x90` the eased intensity, `+0x94` the width (the alpha), `+0xA0` the ground colour × 2, `+0xB0` the side it started on, `+0xB4` the lines, `+0xB8` the segments, `+0xBC` the life.

**Each tick** (`fx_wake_step`): every live segment from the head ages by 1/60 s; the first past the life and all after it drop off. A segment's first line moves by its velocity × max(0, 1 − 3.33 × age) / 60; the others by that and their fan × ((1 − min(20 × age, 1)) × its spray + 1) / 60, each fan's z then falling by its line's step.

The emitter, with speed s = |velocity| (at most 1666.7 cm/s, 60 km/h), e = |lean| × (1 − |brake|) and a = min(1, 0.8 × |`C+0x3B0` · the velocity's direction| + 0.5 e) (`+0x3B0` the board's side in the ground's plane):
- the width term w = clamp(2a, 0, 0.25) + (s > 555.6 ? clamp(2.7 (a − 0.25), 0, 0.35) : 0); the intensity I = s × w × surface word 19;
- spray = (surface word 33 set and s > 1111.1) ? clamp(35 (a − 0.54), 0, 4.5) : 0;
- the emit point P: the board bone's place + its X axis × (118 |pitch| − 40) × stance + its Z axis × 15 × stance, the last negated for a positive lean (stance −1 with the flag `C+0x320`; the first bone table, unit axes);
- the frame: X₂ the second table's X (scaled by the model's scale) × stance, the carve's side S = X₂ × the ground normal, negated for a positive lean.

It emits only on the ground (physics mode 0) with |`C+0x274`| ≤ 0.15, I ≥ 416.7, e ≥ 0.15 and surface word 18 ≥ 0.05; otherwise I is 0. **Starting**: the eased intensity 0, the frame (the ground normal, S, X₂) as it is, the last point P, none laid, the side (lean < 0), the width 0: a segment and its head with spray 0 (so alpha 0); then the width word 18, a second segment and head; running. **Running**: switching sides zeroes I and the eased intensity; on the ground the frame vectors ease (0.8 old, 0.19999999 new), the width toward word 18 (0.7, 0.3) and the intensity toward I (0.8, 0.19999999); while the width is above 0.05 and the intensity above 55.6, a new segment once P lies more than 50 cm from the last, and the head set from P with the spray, every tick, so the head follows the board until the next is laid; otherwise, or off the ground, the width 0, stopped, and the head set once more with spray 0.

`fx_wake_add_segment`: the phase + 1/30, wrapping at 4; the count + 1 up to the ring; the head one back round the ring; the colour the view record's ground colour × 2, each held to 0–1; every line's head vertex u = the segments laid × 0.5, wrapped into [−32, 32) (u − 64 × trunc(u / 64) − 32), and R, G, B the colour × 128; one more laid. `fx_wake_set_head(spray, P)`: per line, with t = i / (n − 1), the fan (S × t² × 0.75 + the normal × t′) × the intensity × (1 + 0.25 × the noise at the phase, 3 octaves), t′ = t but 0.9 t for the last line; the velocity (v − X × |v|) × 0.85 (the eased X); every line's vertex at P − 5 × the rider's ground normal (`+0x370`), alpha the width × 128; the age 0; the spray.

**The draw** (`fx_wake_draw`), unless the debug toggle gp+0x1450 is set, with any live segment: the default state with texture 56 `wake` (`gfx+0x1030`) repeated, Z writes off, ZTST GREATER, ATST ALWAYS (AREF 20), sorted by depth, layer 7, ALPHA_1 mode 5; with d = min(count, ring − 2) above 1, the renderer's line-pair strips (`gfx` vtable `+0x2D4`, `wake_strips_draw` `0x387F08`, [render.md](render.md)) with fade start 1.25 and step (f − 1.25) / count: a strip between each pair of neighbouring lines over the d segments from the head, each pair's alpha × clamp(1.25 + k × step, 0, 1), where f is the oldest segment's life left over the life, × 1.25 when at most 0.8, else 1: the newest full, the tail fading with its age.

## Sparks, grind flashes and board dust (`+0x470`)

Three emitters (`fx_sparks_init`): a dynamic emitter (`mEmitter`, 0x210 bytes, `0x370FF8`) set up from a particle record (`mEmitterData`, 0xD8 bytes) for **dust**, and an emitter block (21 quadwords, "Board Spark Emitter", `0x2F7790`) for **sparks**.

- The dust record: one particle a slot, emitting for ever, time scale 1, size 6 (end 6, spread 4), velocity (0, 0, 600) with spreads 200, 200, 100, drift (0, 0, −800), colour at birth (1, 1, 1, 1) fading to alpha 0 and RGB (0.2156, 0.18, 0.137), alpha blend, the `tmb1`–`tmb8` flipbook at 27 frames a second.
- The sparks block: 30 particles over a 0.4 s cycle, 8 trail copies 0.012 s apart, time scale 1.5, drift (0, 0, −3000); size 7.5 (spread 7.5, no change); lives 0.1 and 0.194; velocity (0, 0, 400) with spreads of 600 on each axis (`0x36CD30`).

**Each tick** (`fx_sparks_step`): the sparks' clock slides by 1/60 (`emitter_slide`). Above 277.8 cm/s (10 km/h): surface word 35 turns sparks on; grinding (physics mode 4) with sparks also turns the flashes on; grinding on a surface with word 34, or riding surface 9, turns dust on. The place is the ground hit + velocity × 0.01.
- **Dust**: on surface 9 brown (0.2156, 0.18, 0.137) with a cap of 0.1, otherwise the ground colour × 2 with a cap of 0.6; velocity = v × 1.2 + the rider's side axis × s × 0.25 × (1 − 2r); a slot emits when r < min(s / 1666.7 × 0.1, cap). Without dust the slot goes in empty.
- **Sparks**: colours from (77, 77, 255, 153) to (255, 51, 51, 102) (RGBA, 0–255: blue-white cooling to red), or magenta (255, 0, 255) at both ends while the trick level's timer `C+0x2F0` runs (or the debug words gp+0x1650, gp+0x1654); the emitting parallelogram at the place spans the board's Z × 15 and X × 90 on the ground, 10 × 10 on a rail (`0x36CA38`).
- **Flashes**: while grinding with sparks, when r > 0.7: three sprites at the place ± 4 cm on each axis, 20–30 in size.

**The draw** (`fx_sparks_draw`): the dust's ring when it has live slots (`dynemitter_draw_coloured`), the sparks (`renderer_particles`, texture 22 `sprk`), and the three flashes (`renderer_sprite`, `sprk`, white). Render states from `fx_sparks_reset`.

## The board's track (`BoardTrailVertices`, `+0x520`)

A groove left in the snow (ported: [ssx3_fx::trail](../../crates/ssx3-fx/src/trail.rs), drawn by `ssx3-game`'s `trail.rs`). **The object** (`fx_trail_init`, `fx_trail_reset`): `+0x10`–`+0x24` six strips of 54 vertices (0x30 bytes: `+0x00` (u, v, 1.0) as ST and Q, `+0x10` R, G, B, A as words, `+0x20` the position, w 1); u per strip 0.25, 0.75, 0, 0.375, 0.625, 1 (the menu's Inner, Outer and Base U) and v the ring slot's parity; `+0x04`, `+0x08` the two crests' widths (1); `+0x8C` the head, `+0x90` the count, `+0x94` the state (2 at reset; 0 stopped, 1 started, 2 laying); `+0x9C` the depth, `+0xA0` the level; `+0xB0` the ground where the last section was laid, `+0xC0` the last travel direction ((0,0,0)), `+0xD0` the side it was laid with ((1,0,0)), `+0xE0` a cooldown. Across the track the strips lie in the order 2, 0, 3, 4, 1, 5: outer foot, crest, groove edge, groove edge, crest, outer foot.

**When** (`fx_trail_on_snow`): in physics mode 0, or mode 2 (the tumble) outside the tumble's air (the machine's `+0x30`), or driven by the interface with `+0xB00`; not on the tick a skate (anim 0x16, layer 2) passes its marker 0 without marker 1 (the instance's `+0xB0`); only on snow, the depth by surface (`+0x438`): 0, 5, 6, 12 packed (5), 1 loose (0), 2 and 13 powder (−20), 3 deep powder (−40) (gp+0x14B8–0x14C4), else no track.

**The step** (`fx_trail_step`, riders' tick phase 11). Off the snow: nothing when stopped; just started, the head goes back three sections and the count down three; laying, the section before the head (the current one, head − 1) is pinched (strips 3, 2 onto 0; 4, 5 onto 1), the head takes strip 1's place and colour on all strips with alpha 0, the current section's strip 1 alpha 0 (the loop clears strip 1 each time round); stopped. On the snow: a stopped track moves its head on three; the level = 9 − 0.2 × the depth (Height Scale, Depth to Height Scale). **The board's corners**: in mode 0 (or interface-driven) the board bone's (`+0x8A4`, the second bone table `+0x780`→`+0x34`) place P ± X × 87.5 ± Z × 17.5 (its rows 0 and 2), during a press (`+0x330`) the end lifted pulled in by min(175, 140): with an anim 0x17–0x1E playing on layer 2 the nose end, otherwise the tail end, both swapped by the stance flag `+0x320`; in other modes the two hands (`+0x8B0`, `+0x8B8`) and the board's tail ± Z × 17.5 (or, the board lost `+0x150`, the bones `+0x918` and `+0x8E8`). **The travel** d: the velocity (`+0x1E0`) normalised (the last travel below 0.01 cm/s), made square to the ground normal n (`+0x370`), normalised; the side s = d × n, turned to the side the last section was laid with. Of the corners, the one furthest along s and the one furthest against it (ties broken in a fixed order, so a board exactly along its travel pinches the track to one corner) are put on the ground plane through the hit g (`+0x460`); in mode 2 both are drawn in to 0.75 of their side offsets. The head's strips 2, 0, 3 take the outer one, 4, 1, 5 the inner one. **The slide**: from the outer corner's offsets along d and s, θ = atan(|along| / |side|), w = clamp(4θ/π) below π/4 and clamp(2 − 4θ/π) above, × speed × 0.0036 when that is at most 1; the track's centre c = g + d × w × (the lesser of the two corners' along-offsets); the edges c + s × each side offset. **The profile** of the current section, with t the unit vector from the outer edge to the inner, k = min(`+0x454`, 0) × n (the board pressed in) and the level along n: strip 2 the outer edge − t × 2.9 × (|min(`+0x454`, 0)| + 10) + 2k, strip 0 the outer edge − t × 5 × width₁ + level, strip 3 the outer edge + k, strip 4 the inner edge + k, strip 1 the inner edge + t × 5 × width₂ + level, strip 5 the inner edge + t × 2.9 × (…) + 2k (Inner and Outer Width Scale 5, 2.9). **The colour** of the current section and the head, every strip: the rider's view record's ground colour (`+0x28`, kept as A, R, G, B) × 255, held to 0–255, A into the alpha. **A head that fell behind** (strip 0's or strip 1's head-to-current offset along d negative) folds: only the inner side behind, the head's 4, 5, 1 onto its strip 0; only the outer, 3, 2, 0 onto its strip 1; both, 3, 2, 0 onto the current strip 0 + 5d and 4, 5, 1 onto the current strip 1 + 5d. **Starting** (state 0): the section before the current one all on the current strip 1's place and colour with alpha 0, the current section's alpha 0 and pinched; the count up three (at most 54); state 1. **A new section** (`fx_trail_section_due` with d · the last travel): unless cooling down (a tick less), when just started (then a two-tick cooldown), or the ground has moved 110 cm (30 when interface-driven) since the last, or the travel's cosine with the last is below 0.999: the ground kept, the side kept, the two widths 1 + 3r from the effects' generator (two draws, Inner Position Jitter 3), the head on one (the count up one, at most 54) taking a copy of the old head's points and colours, state 2. Last, the travel kept and `+0x0C` toggled (read by nothing found).

**The draw** (`fx_trails_draw`, once for all riders): for each trail with a count above 1, the sections from head − count + 3 to the head (count − 2 of them), at most the newest 48, as (the strips, the first section, the count, 0, 1/16) to the renderer (`gfx` vtable `+0x2CC`, `trail_draw` `0x3869C8`, below). The colour taken by the trail is the ground colour (below, *The view records*): the lit terrain under the board, so tracks in shade are blue.

## Boost ribbons (`cSpeedBoostStreamerFX`, `+0x610`)

While boosting on the ground, a ribbon from each hand streaming back as the rider moves and one along the ground under the board, added onto the frame (ported: [ssx3_fx::boost](../../crates/ssx3-fx/src/boost.rs), drawn by `ssx3-game`'s `ribbon.rs`). **The object** (`fx_boost_streamer_init`, its reset `0x2E6368`): `+0x04` the length (cm), `+0x08` the alpha, `+0x0C` the width (cm), `+0x10` the texture's scroll; the board's ring: `+0x14` its count, `+0x18` its total length, `+0x20` the rider's last place, `+0x30` its newest, `+0x40` the travel's side ((1, 0, 0) at reset), `+0x50` + 0x1C × k its 30 entries (the distance from the newer entry, two points); `+0x398` the texture (57 at reset); the hands' ring (`cSpeedBoostStreamerFX`, 20 entries of two points, 0x280 bytes, at `+0x3AC`): `+0x39C` its head, `+0x3A0` its count, `+0x3A4` the most (20 for a player, `C+0x870` ≥ 0; 18 for an AI rider), `+0x3A8` in the air last tick.

**Each tick** (`fx_boost_streamer_step`): **on** while not in the air and the boost `C+0x2FC` > 0 or a speed boost `C+0x2E8` > 0; landing (in the air last tick, not now) empties both rings (the counts and the total 0). **The colour is the trick level**: level 11 `prbn` (purple), a speed boost (> 0.01) `brbn` (blue), levels 0–4 `yrbn` (yellow), 5–9 `orbn` (orange), 10 `rrbn` (red), with scroll rates 0.01, 0.01, 0.002, 0.005, 0.01 (the debug words gp+0x1658, gp+0x165C, gp+0x1660, off, force blue, red, orange). On, with w = clamp(max(boost, speed boost), 0, 1): the length (400 + 400 w) × speed / 3333.3, the width 6 + 9 w (50 at level 11), the alpha 1; off, all three × 0.95 a tick. With "Enable Speed Boost Streamers" (gp+0x1628, on): on, the hands' ring advances (the head + 1 round 20, the count + 1 up to the most), the old head copied into the new, and every entry's two points move 1.4 cm apart along the frame's side (`C+0x1A0`); off, the count one less. While it holds any, the head's points are the two hands (`C+0x8B0`, `+0x8B8`, the one less along the side first) less 0.7 × the hips (`C+0x89C`): the draw adds 0.7 × the hips of its own time back, so the ribbons trail 30 % of the rider's movement; and the scroll moves by −rate × speed / 60, wrapped to 0–1.

Then **the board's ring** (`boost_board_ring`, `0x2E6930`), while the length or the total is above 0 and the rider moves: a new newest entry (when full, the oldest's distance taken off the total first) whose distance is 0, the one before it taking the distance the root (`C+0x110`, the `+0x6C0` vtable's `+0x2C`) moved (0 for the first two), added to the total. Its points: of the board bone's four corners (place ± X × 75 ± Z × 17.5, X negated with the stance flag; during a press `C+0x330` the other end's two moved 150 along X onto the pressed end's: the nose with anims 0x17–0x1C, 0x25 or 0x26 on layer 2, else the tail), each offset from the ground point (`C+0x460`) along the travel's side q = v × the ground normal (turned to the last one's side, kept unnormalised), scaled by the largest; the least (a nose corner preferred when within 0.5) and the most (likewise), in the fixed order c₀ (nose, −Z), c₁ (nose, +Z), c₂, c₃, so exact ties fall to the tail's; each put on the plane 10 cm above the ground along the normal. Last, while the total exceeds the length, the oldest go, three kept when the length is above 1.

**The draw** (`fx_boost_streamer_draw`), with "Enable SpeedBoostFX" (gp+0x164C, on), while the hands' ring holds any, the length is at least 3 and the alpha at least 0.05: the default state with the texture repeated, Z writes off, ZTST GREATER, ATST ALWAYS (AREF 20), sorted by depth, layer 7, ALPHA_1 mode 7 (Cs × As + Cd). Each hand's ribbon (with at least two entries; `gfx_draw_strip` twice): per entry k from the head, its point + 0.7 × the hips ± the side × width / 2 (S 0 and 1), T = the scroll + k / count, colour (255, 255, 255) and alpha the alpha × (1 − k² / (count − 1)²) × 128. The board's (with at least two entries; `gfx_strip_begin` `0x379DA0`, `0x379F70`): per entry k from the newest, its two points (S 0 and 1), with t the distances summed over entries 0 to k in the ring's storage order (not from the newest: the game's walk) over the lesser of the length and the total, T = the scroll + t, alpha clamp(alpha × (1 − t), 0, 1) × 128, colour 255.

## Trick-boost glow and board ghosts (`+0x9C0`)

While a trick boost runs (`C+0x2EC` > 0: script native 27 kind 2 and landing tricks, [scripts.md](scripts.md); or the debug gp+0x1648): **the rider's model is lit at double colour** (`0x392938` and `0x3928E0` on the machine's `+0xD30` with (2, 2, 2)), and in the air the board's outline is kept three deep (corners: board bone ± X × 70 ± Z × 18, and two points ∓ Z × 12), drawn by `fx_trick_glow_draw` (read 2026-10-08) with two outlines or more as four strips round the hull (corners 0–1; the second end, then 1–2; 2–3; the first end, then 3–0), each outline a pair of vertices grey at half (127, alpha 64), S 0 or 1 across, T from 1 at the newest to 0 at the oldest, an end white at full (255, alpha 128) at S ½, T 0; texture 62 `psmr` (`gfx+0x1048`) clamped both ways, ALPHA_1 mode 7, no alpha test, ZTST GREATER without Z writes, sorted, layer 7. The outline's matrix is the board bone's unscaled one (`Model+0x30`). Not in the air, no ghosts. Ported: `ssx3_fx::ghost`, drawn with the ribbons (`ribbon.rs`); the additive board through `RiderMaterial::set_additive` ([render.md](render.md), *The machine's lights*).

## The air ribbon (`cAirStreamerFX`, `+0xAD0`)

In the air, a thin ribbon from each end of the board streaming back as the rider moves, added onto the frame; during a trick boost, wide, purple and scrolling (ported: [ssx3_fx::air_ribbon](../../crates/ssx3-fx/src/air_ribbon.rs), drawn by `ssx3-game`'s `ribbon.rs`). **The object** (`fx_air_streamer_init`, its reset `0x2EF3C8`): `+0x04` a ring of 25 entries of two points (800 bytes), `+0x08` its head, `+0x0C` its count, `+0x10` the texture's scroll, `+0x14` the most (25 for a player, `C+0x870` ≥ 0; 18 for an AI rider).

**Each tick** (`fx_air_streamer_step`): in the air (physics mode 1) the head's points are the board bone's place less 0.7 × the hips' ± the second table's X (scaled) × 90 (the draw adds 0.7 × the hips back); on even game ticks the ring advances, the count + 1 up to the most, the head copied into the new one (which the next tick sets again). Not in the air, the count goes down by two a tick. The scroll moves by −speed / 6000 a tick, wrapped to 0–1.

**The draw** (`fx_air_streamer_draw`), with more than one entry: the default state, Z writes off, ZTST GREATER, ATST ALWAYS (AREF 20), the opaque bucket, layer 8, ALPHA_1 mode 7 (Cs × As + Cd). During a trick boost (`C+0x2EC` > 0, or "Test Trick Boost" gp+0x1648, off) texture 61 `prbn` repeated, the width 37.5, the colour 0.5 (gp+0xA9C, a constant) × 255, alpha scale 1 and T from the scroll; otherwise texture 63 `strm` clamped both ways, the width 15, the colour 255, alpha scale 0.3 and T from 0. A strip from each end (`gfx_draw_strip` twice): per entry k from the head, its point + 0.7 × the hips ± the board bone's Z (second table) × width / 2 (S 0 and 1), T advancing by 1 / count, alpha the scale × (1 − k² / (most − 1)²) × 128.

## Anger (`cAngerFX`, `+0xAF0`)

For **AI riders only**, a pulsing coloured glow per player watching (`fx_anger_step`): for each view k, the AI's aggression toward the view's rider (`ai_aggression`, [ai.md](ai.md)) picks a colour (four slots at `0x4D5530`, `0x4D5540`, `0x4D5550`, `0x4D5560` for aggression ≥ 4, 3, 2, below 2; RGBA with the first word overwritten by alpha × 0.8; filled by the area's static initialiser, `0x2F68B0`: (1, 1, x, x) and (1, 1, 0.5, x) for the first two, x not traced). At aggression 2 or more the alpha rises toward 1 by 0.1 a tick; below, it falls by 0.0667. Three flicker counters (41, 31 and 24 frames) start on a change of aggression and run to their end, and the two outputs are alpha × the product of three table values (`0x488810`, `0x488960`, `0x488A60` and `0x4888B8`, `0x4889E0`, `0x488AC0`; each starts at 1 and swings between about 0 and 6): bursts when the AI gets angrier. Off for an interface-driven rider and while the race state's first word is 1–9. Drawn by `fx_anger_draw` (skimmed).

## The marker beam (`+0xB00`)

A tall beam of light over a rider (`fx_beam_draw`): an 8-vertex strip with texture 43 `beam` from the head bone up the camera's up axis, 170 cm wide (± 85 along the camera's side): alpha 0 at the head, full at 130 cm, full at 201.3 m, 0 at 202.6 m. Its colour pulses once a second (`fx_beam_step`, players only; the rate gp+0x253C = 2π) between (alpha 0.7, RGB 1, 0.7, 0.7) and (0.5, 1, 0, 0) as t = 0.5 + 0.5 sin(phase). **Shown**: with one player, over AI riders when the mode byte `0x535612` is 4 or 5 and the event's kind (`GameModule+0x78`'s `+0x1BC`) is 14–16; with two or more, over the other player (not the one this view follows); with `0x534530` set, over riders without `C+0x87C`; never over an interface-driven rider.

## Snow spray (`DynamicSprayEmitter`, `+0xB40`)

The board's snow: ten dynamic emitters (tag `DynamicSprayEmitter`, 0x14B0 bytes) and ten records built in code (`DynamicSprayData`, 0x910 bytes: 0xE8 each, a 54-word particle record then four velocity factors: `+0xD8` × the rider's velocity V, `+0xDC` × the normal n, `+0xE0` × n × |v|, `+0xE4` × the side direction × |e| × |v|), and a list of 30 body bones (`BoneIndicies`, from `0x2DF1F8`'s names, `shinleft` …).

| Rec | Count | Scale | Size, end (spread) | Life | Edge; velocity | Velocity spreads | Drift z | Alpha (end) | Texture | Factors (V, n, n·v, side) | Used by |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | 2 | 2.5 | 10 → 35 (10) | 0.6 | (5, 5, 5) | 50 each axis | −150 | 0.4 (0) | `spry` | 0.4 | the plume behind the board |
| 1 | 5 | 1 | 8 → 0 (6) | 1 | — | 200 | −3000 | 1 (1) | `tmb1` ×8, 30/s | 0.4, 1000, 0.02, 0.15 | carve |
| 2 | 6 | 1 | 2.5 → 2.5 (1.2) | 1 | — | 200 | −3000 | 1 (1) | `tmb1` ×8, 45/s | 0.4, 1000, 0.02, 0.3 | carve |
| 3 | 3 | 1 | 3.5 → 0 (1.2) | 1 | — | 100 | −2500 | 1 (1), RGB 0.2 | `tmb1` ×8, 45/s | 1, 900, 0.12, 0.25 | dust |
| 4 | 1 | 1.1 | 5 → 32 | 0.45 | — | x 40, x 40, z 40 | +300 | 0.08 (0) | `brth` | 1 | breath |
| 5 | 2 | 4 | 55 → 170 (25) | 1 | (60, 60, 10); (0, 0, 400) | 500, 500, 200 | −1800 | 0.6 (0) | `impt` | — | big landing puff |
| 6 | 1 | 4 | 30 → 60 (20) | 1 | (10, 10, 0); (0, 0, 200) | 60, 60, 0 | −1250 | 0.5 (0) | `impt` | — | landing puff |
| 7 | 2 | 1.5 | 30 → 65 (15) | 0.6 | — | 40 | −20 | 0.3 (0) | `spry` | 0.65, 20 | side curtain |
| 8 | 1 | 1.75001 | 40 → 65 (10) | 0.8 | — | — | — | 0.35 (0) | `spry` | 0.3 | clumps off the board |
| 9 | 2 | 1.5 | 0.00001 → 51.22 | 0.4 | — | 200 | — | 0.25 (0) | `spry` | 0.8 | snow off the body |

(All emit for ever (ring of ceil(life × 60) slots), alpha blend (1), no life spread, colours otherwise white, no colour spreads. The record keeps the count, trail, texture, blend and frame count as integers (words 0, 1, 49, 50, 52). An AI rider's (`C+0x870` < 0, `+0x124` = 0; `fx_spray_player_records`) landing puffs are smaller: record 5 24.75 → 76.5 (5), record 6 19.5 → 39 (8). A flipbook starts on a random frame (`dynemitter_setup`: frames × `rand_clock`).)

**Which run** (`fx_spray_lod`, at the reset and whenever `C+0x898`, the level of detail, changed; `+0x174` of each ring): at level 0 the plume (0) and the landing puffs (5, 6), the breath (4) for a player's rider or an interface-driven one (`C+0xAC4`), and the carve (1, 2), dust (3), curtain (7), clumps (8) and body snow (9) for a player's rider; at level 1 the same but no breath and no body snow; at level 2 the big puffs (5), and the small ones (6) for a player's rider. A ring that is off isn't ticked or drawn (it keeps its slots for when it comes back). The level of detail (`rider_lod` `0x121F30`, each draw): the rider's depth in the view × tan of the view's float `gfx+0x6D38` (+ 0x230 a view, presumably its field of view) × 0.01: under 6 level 0, under 10 level 1, else 2.

**Each tick** (`fx_spray_step`): it measures e = −lean × (1 − |brake|) (negated with the stance flag, `+0xB4`), the speed (the movement object's velocity, `+0xB8`), the velocity's direction (`C+0x1E0` normalised, `+0xC0`), whether the board is down (`+0xB0`: not physics modes 1, 2 or 4, not state 9, interface conditions), the board bone's matrix (`+0x50` its X axis, along the board; `+0x30` Y, up; `+0x40` Z, across; `+0xA0` its place), the surface record, the colour (`+0x90`: the view record's ground colour's RGB × 2, alpha 1) and the press direction (`+0x12C`: 0 without a press (`C+0x330`); with one, +1 for the layer-2 anims 0x17–0x1C, 0x25, 0x26 and −1 for the others, both negated with the stance flag). **A landing**: when the speed fell by more than 555.6 cm/s between ticks × 59.999996 while above 555.6 cm/s (not in state 9), the board down, a puff is requested (`fx_spray_request_puff`, as a landing) with half that fall (all of it, from 27.8, when interface-driven) at the board + 10 cm along the normal `C+0x370`. **A request** (`+0xE0` the strength, `+0xF0` the place, `+0x100` the normal, `+0x110` the surface, `+0x114` landing): taken only when stronger than the one pending and more than 180 cm (100 with `+0x124`) from the last request's place (which stays when a puff ends); one not from the landing test counts double. The other requests come through `0x111AA0` (as not landings): **a clean touchdown** (`rider_land_tricks` from `air_touchdown`, also `rider_instance_push` and `rider_catch_rail`) with the speed |`C+0x1E0`| at the touchdown (`0x139D54`), at the contact's point, normal (`+0x10`) and surface (`+0x4C`); the crash's touchdowns (`rider_crash`, `tumble_air_post`, `phys_tumble_ground`) and an interface-driven probe (`0x1242B0`), not read. So every jump's clean landing asks for a puff of twice its speed, which the landing test's request (a few cm away) can't replace. Then each emitter that runs, in this order (a rule's emitter takes the last place, velocity and colour given when a tick passes none; ticks that don't emit leave an empty slot):

- **Carve** (`fx_spray_carve`, emitters 2 then 1, while 1 runs). A pending puff above 55.6 not from the landing test bursts both at its place (+ (±55, ±55, 0) in mode 2), velocity (n_puff × 1200 + (±500, ±500, 0–500)) × min(1, speed / 2.52)² (× 0.4 without surface word 25) × min(1, strength / 833.3) + 0.75 V; nothing else that tick. Otherwise, with surface word 28 or 29 above 0.01 and the board down: a = clamp(min(1, 1.5 × |`C+0x3B0` · direction|) + 0.8 (|e| + 0.2), 0, 1) (`C+0x3B0` the board's side in the ground plane), b = max(3 (|brake| − 0.2), |`C+0x274`| − 0.4) (the press's hold). Carving (b < a): k = a × clamp((speed − 555.6) / 1944.4, 0, 1.2); skidding: k = b × clamp((speed − 416.7) / 833.3, 0, 1.2). Each emitter: the place is the board jittered (`fx_spray_jitter`: h = 55 (1 − |press|), along X by 55 press − h + 2h r, across Z by 20 r − 10), and it emits when r < k × its word (28 for 2, 29 for 1). Carving, the velocity is V f₀ + n f₁ + n f₂ speed + s |e| f₃ speed, s = X × n (negated when e < 0); but on a surface with word 30 while the wake runs (machine `+0x3B4` ≥ 1) it follows the wake: w = the newest wake segment's outer line's fan vector (segment `+0x3B8` of the ring `+0x3BC`, at 16 × (lines `+0x464`) − 16), f = word 31 + (word 32 − word 31) r, velocity w f + s |w| f (0.8 r − 0.3) + X |w| (0.05 − 0.1 r) + n × 0.84 |w|. Skidding: 0.8 V + n × 1100 × min(1, speed / 1250) + (±200, ±200, 0–200) × the same. Without word 28 or 29 or off the board, both tick empty at the board with velocity zero.
- **Light dust** (`fx_spray_dust`, emitter 3): on the board, when r < word 27: the place the board + Y × 15, jittered; k = max(a, 0.3 × clamp(3 (|brake| − 0.2), 0, 1)), × clamp((km/h − 20) / 60, 0, 1), emitting when r < that; velocity the record's factors with s (no |e|).
- **Plume** (`fx_spray_powder_plume`, emitter 0): on the board above 222.2 cm/s on a surface with word 22 (surfaces 0–3 and 13, `surfaces_build`), unless an attached board emitter runs (`Rider+0x88C`'s `+0xA0`): every tick, at the board + Y × 15 jittered, 0.4 V.
- **Breath** (`fx_spray_breath`, emitter 4): from the mouth (the head bone's matrix × (−3, 0, 4, 1)), below 1111.1 cm/s (above, the owed puffs `+0x14` clear). Exhaustion (`+0x1C`) is 1 while the layer-2 anim's category is 0x1E (the get-ups, 0x185–0x198), else falls by 1/600 a tick. The phase (`+0x18`) flips when its clock (`+0x20`, +1/60 a tick) reaches its length (`+0x24`): exhales last 0.4 s, inhales (1 − exhaustion) × 0.6 + 0.4 s. The strength is (exhaustion + 0.5) × (1 − 0.04 (T + 5)), clamped 0–2, with T the view's weather value 5 (`fx_view_temperature`; 10 by default: 0.2; none from 20). While exhaling with strength above 0.02, the owed count grows by (18 + 6 r) / 60 and each whole one is a puff: velocity V + the head's Y × 150, colour (1, 1, 1, strength).
- **Landing puffs** (`fx_spray_landing_puffs`, emitters 6 and 5): a pending strength above 27.8 on a surface with word 24, else both tick empty and the strength is 0. Emitter 6, or 5 when word 25 is set and the strength is above 277.8, which also asks for **lens splashes** (`splash_request(strength, place)`, unless interface-driven): at the place + n_puff × 20 (45 for 5), + (±25, ±25, 0) (±60 with word 25 for a player's rider); velocity (V − n (V · n) × 0.75) × 0.3 for a landing, 0.4 otherwise; colour the ground's with alpha `+0x120`: 0.5 for a landing, 1 otherwise, rising at once and falling by 0.8 old + 0.19999999 new. The other emitter ticks empty at the place. The body-snow timer `+0x04` grows with k = min(1, strength / 3333.3) × (0.5 for emitter 6, 1 for 5): in mode 2 by 2k unless at 2; otherwise by 1.5k for a request not from the landing test unless at 1.5, by k for a landing's unless at 1; held to 2; with emitter 6 not at all once at 1. The strength then × word 26 (× 0.4 more for an AI rider), or 0 below 83.3.
- **Side curtain** (`fx_spray_side_curtain`, emitter 7): d = min(1, 2 |side · direction|), g = min(1, (speed − 416.7) / 1250) (not held at 0), r drawn every tick; on the board, with word 20, |press| < 0.2 and ((|lean| + d) − 0.1) g² ≥ 0.4 r: from the board + n × h × word 21 − V × 3/60 × h, h = r + 0.5; velocity 0.65 V + 20 n + 0.3 (V − X' speed), X' the board's X negated with the stance flag (the side term s × speed is multiplied by 0, `0x2E1B14`).
- **Body snow** (`fx_spray_body_snow`, emitter 9): while its timer runs and the speed is above 83.3, the next of the 30 body bones (`fx_spray_find_bones`: shinleft, footleft, shinright, footright, thighleft, thighright, hips, lowerspine, middlespine, upperspine, neck, clavicleleft, handright, bicepleft, biceptwistleft, then the first ten again from shinleft to middlespine, forearmleft, handleft, clavicleright, bicepright, biceptwistright, forearmright) sheds snow at its place: 0.8 V, alpha min(1, 1.5 t); the timer falls by 1/60 (not in mode 2). Otherwise an empty slot at the hips.
- **Clumps** (`fx_spray_board_clumps`, emitter 8): on the board on a surface with word 23 ≥ 0.01 the timer `+0x10` builds by 0.010000001 a tick to word 23; otherwise it falls by 1/60; it clears below 277.8 cm/s or when off the board falling faster than 3333.3 cm/s. Not building, with the timer above 0: clumps at the board jittered, 0.3 V, alpha min(1, 1.25 t) × clamp((v_z + 3333.3) / 3333.3, 0, 1) when falling.

**The surface words** (`surfaces_build` `0x2C2C40`, words 20–33): surface 0 (snow): no curtain, plume, clumps 2, puffs, no big puffs, decay 0.15, no dust, carve 1.0 and 0.1, follows the wake at 1.8–2.4; 1: curtain, plume, 3, puffs, 0.2, carve 1.1 and 0.32, wake 1.2–1.3; 2 and 3 (powder): curtain, plume, 4 and 5, puffs and big puffs, 0.2, carve 1.0 and 0.4, wake 1.1, wake spray (word 33); 13 as 3. The rest have no curtain, plume, clumps or puffs; their carve chances are 0.5 and 0 (4, 11, 14: 0.4 and 1.0; these three don't follow the wake), 1.0 and 0.4 (5, 6, 8–10, 12) or 1.0 and 1.0 (7, 15–18); dust 0.2 on 7, 16, 18 and 0.6 on 8. Word 21 is 45 everywhere, 31–32 1.1. (Words 18, 19: 1.0 and 0.5, 0.78, 1.0, 1.05 on 0–3 and 13; 0.75 and 0.4 on 6. Word 34 on 0–4, 9, 11, 13, 14; 35 on 7, 8, 10, 16–18.)

**The draw** (`fx_spray_draw`, while `C+0xB18`): each ring that runs and has live slots (`+0x1E0`) through `dynemitter_draw_coloured` on layer 7. Its render state (`dynemitter_setup`, from the default `0x500E20`): the depth-sorted bucket, ZTST GREATER, Z writes off, no alpha test, ALPHA_1 mode 5 ((Cs − Cd) As + Cd) for blend 1; routine 320, its sprites capped at 128 pixels. Layer 7 is the snowfall's: after the depth fog. Ported: `ssx3_fx::spray`, `ssx3-game`'s `spray.rs`.

## The fist's glow (`+0xC70`) and the button code (`+0xD20`)

**Punch glow** (`fx_punch_glow_step`): while the punch's power `C+0x350` is above 0 ([rivals.md](rivals.md)), in the wind-up (0x146, 0x147) or the punch (0x143, 0x144, between its markers), four sparkles at the punching hand (by the anim and the stance) × (8, 0, 0), jittered ± 3 × power, size 15 + 15 × power × r, colour (1, c, c, c), c = 0.9 × power × r.

**The button code** (`fx_cheat_step`, `fx_cheat_read_code`): not an effect. Three in-game actions report to it (`0x2F67F0`): a boost press (`rider_boost`), `rider_rail_jump` and `rider_jump_to_target`. The boost presses counted between rail jumps must be 5, 1, 0, 4, 1, 0, 3, 1, 0 (table `0x445A30`); a wrong count locks it until a jump to a target. Entered, the rider is held at trick level 11 with a full meter, 60 s on the trick, trick-boost and speed-boost timers and no drain; at level 11 with boost its speed is pulled toward `C+0x30C` (by `C+0x314`) and its velocity toward the board's heading (by `C+0x310`). A jump to a target then toggles `C+0x308`; a rail jump and a jump to a target in the same tick switch it off (over the next ticks, gp+0xAE8). It runs only when the rider's `+0x6C0` vtable `+0x4C` says 0, and not with `0x534530` set. Level 11 is what turns the boost ribbons purple. Saved and restored with the rider's state (`0x2F6780`, `0x2F67B8`).

## Attached and outfit emitters (`Rider+0x88C`, `+0x890`)

**Attached emitters** (`cAttachedDynamicEmitter`; built by `rider_construct` through `fx_attached_emitters_new`, types from `AttachedEmitterTypeData` read by `0x2F80D8`): up to ten dynamic emitters on the rider's bones (`fx_attached_emitters_step`, phase 12). Each type gives a particle record, velocity factors (`+0xD8`–`+0xE0`, as the spray's), an offset (`+0xE4`) and a velocity (`+0xF0`) in the bone's axes, a speed window in km/h (`+0xFC`, `+0x100`), a chance (`+0x104`, below 0.99 a random gate) and a noise gate (`+0x108`, rate `+0x10C`). Bones 0x17 and 0x18 are the board's ends (± 75 cm), 0x19 anywhere along the board (170 × r − 85, ± 14). **Outfit emitters** (`fx_outfit_emitters_sync`, when marked dirty): the rider's outfit (the back end's character and outfit data) lists parts with up to two bones and emitter types; each is found or added (`0x2EC8E8` → `fx_attached_emitter_add`), and the rest of 15 slots removed (`0x2F1F40`). So some outfits carry particle effects.

## The view records and the WorldPainter

**Eight records** at `0x4F9D70` + 0xF0 × i (`fx_views_init`): 0–5 for riders, 6 and 7 for the two cameras (the snowfall and the sun read those). Each holds nine WorldPainter queries ([worldpainter.md](worldpainter.md), *The query*): `+0x00` camera, `+0x04` fog, `+0x08` light glow, `+0x0C` screen tint, `+0x10` sky box, `+0x14` sun, `+0x18` surface, `+0x1C` lighting, `+0x20` weather; then `+0x24` a shade fade, `+0x28` the ground colour (RGBA), `+0x38` a second colour, `+0x50` the rider's light set (0xA0 bytes).

**`fx_view_step(x, y, f, view)`** (riders' tick phase 9): all nine queries at (x, y). For a rider (views 0–5): the WorldPainter location (gp+0x788) from the ground instance's id (`C+0x430`, its low byte; view 0, or the race state's track with gp+0xA84); the shade fade × 0.9, + 0.1 while `C+0x3FC` is set (set by `0x137138`, cleared each tick); **the ground colour** (kept as A, R, G, B): in the air (physics mode 1) from the landing predictor's target patch, by height (`0x2ED060`, skimmed); on the ground, when the ground instance (`C+0x430`) is a loaded terrain patch, sampled there (`C+0xAAC`, `+0xAB0` its (s, t); in physics mode 4 not sampled) and eased toward (`fx_ground_colour_ease` `0x2ECEF8`: by 0.9 a tick, or all the way when the snap flag gp+0xA80 is set; the flag then cleared); on anything else eased by 0.9 toward (0, 1, 1, 1), alpha 0. The air, a rail on a patch and anything off the terrain set the flag (1 at boot), which all riders share, so the next terrain sample of any rider snaps. `fx_patch_colour_sample` takes the patch's layer of mode 5 (header word 3, three bits a layer; the lightmap) at its rectangle, x + w s, y + h t (s, t held to 0–1), and the layer of mode 1 (the texture) at its corner coordinates interpolated by s and t (+1000, the fraction kept), through the renderer's texel sampler (`gfx` vtable `+0x1D4`, `0x388540`, as (A, R, G, B) / 255): the colour is (T − L) × 2 L.a per channel × (0.55, 0.535, 0.55) (`0x4FA500`, from `0x4D5270`, set by `0x2F68B0`) with alpha 0.5, the second colour that over T with alpha 0.5. So the sample is the terrain as the GS's two passes light it, at about half scale (the GS's 1.0). The game's (s, t) on a patch run along the port's (v, u). **The light set** (read 2026-10-08; ported: `ssx3_fx::light::ViewLighting`, from the ground colour after this tick's ease): out of shade (the shade fade at most 0.1, [gp−0x3968]), the Lighting setting's first and second named sets (`fx_view_lighting_set0`, `_set1`, `0x2EE040`, `0x2EE068`: the name through the getter `+0x12C`, `+0x134`, or the debug name at gp+0x2540 while gp+0xA8C; to a set by `irradiance_by_name_cached` `0x2EDD38`: an empty name the default gp+0x12EC, another `irradiance_find`, 0 when none matches, the index cached in the name's first word behind the marker 0x00123400 by `irradiance_cache_name` `0x2EDCF8`) weighted g·s and 1 − g·s, g the second colour's brightness (`fx_colour_brightness` `0x2EDC28`: luma 0.299 R + 0.587 G + 0.114 B; 0 up to 0.1, 1 from 0.45, between them ((luma − 0.1) / 0.35)^0.60011756 by `logf` and `expf`, held to 0–1; constants [gp−0x3964]…[gp−0x394C]), s the setting's first value (`fx_view_lighting_value0` `0x2EED18`, slot `+0x14C`); in shade the third set (`_set2` `0x2EE090`); the record's set (`+0x50`, zero at boot: `fx_views_init` doesn't touch it) becomes that × 0.5 + itself × 0.5 (gp+0xA98, 0.5, read only here). The shade: `C+0x3FC` is set by script native 74 (`0x303CA8`) for the touching rider (location 30's tunnel volume) and cleared by `rider_tick_begin`. Both colours start at (1, 1, 1, 1) (`fx_views_init`); off the terrain the second eases toward `0x4FA540`, (1, 1, 1, 1) (copied from `0x4D5290`, which `0x2F68B0` fills with 1.0).

**The getters** (`0x2EDD98`–`0x2EF000`, 72 bytes each): view → the query's setting object → its vtable slot → the value. The slot gives the value, 8 bytes apart in type order:

| Setting | Slots | Getters | Read by |
|---|---|---|---|
| camera | `0x30` | `0x2EE0E0` | the camera (`0x15E6D8`), the view settings |
| fog (6) | `0x38`–`0x60` | `0x2EE6E8`–`0x2EE850` | the view settings |
| light glow (7) | `0x68`–`0x98` | `0x2EEAD8`–`0x2EEC88` | the view settings |
| screen tint (6) | `0xA0`–`0xC8` | `0x2EE898`–`0x2EEA78` | the view settings |
| sky box | `0xD0` | `0x2EE128` | `gamemodule_tick` |
| sun (9) | `0xD8`–`0x118` | `0x2EDD98`–`0x2EDFD8` | `sun_update`, `sun_draw` |
| surface | `0x120` | `0x2EED60` | the view settings |
| lighting | `0x128`–`0x140` (4 entries), `0x148`, `0x150` | `0x2EEE10`–`0x2EEF18` (via `0x2EE040`–`0x2EE0B8`), `0x2EED18`, `0x2EECD0` | `fx_view_step`, `rtl_instance_lights`, the rider (`0x1220D8`) |
| weather (19) | `0x158`–`0x1E8`, also `0x200`, `0x208` | `0x2EE170`, …, `0x2EE6A0`, `0x2EEDC8`, `0x2EEF70`, `0x2EF000` | the snowfall, `rider_wind`, the slides, the breath, `0x12B7F0`, `0x12B948` |

Weather values by use: 3 and 4 the wind's strength and angle (`rider_wind`), 5 the breath's temperature, 10 to gp+0x153C, 12–14 the slides' dust colour (`slide_start`), and 0–3, 6–9 and 11–18 the snowfall (below).

**`vfx_view_settings_apply(view)`** (from `VisualEffectsMan`'s tick, per view): unless their debug overrides (gp+0x1250, gp+0x1504, gp+0x12F4) are set, the fog's, the screen tint's and the light glow's values go to globals (gp+0x1254…, gp+0x150C…, gp+0x12FC…); and into the graphics manager's per-view arrays: `+0x8C` gp+0xA84, `+0xAC` the surface value, `+0xCC` the camera value, `+0xEC`–`+0x18C` the six fog values, `+0x1AC`–`+0x24C` the six tint values. The renderer then applies them (`gfx` vtable `+0x39C`); how fog, tint and glow are drawn is the render area's (`0x3907B0`, `0x390A70`).

## Snowfall (`SnowFall`, group 2)

`snowfall_new`: six boxes of falling snow per view (tag `SnowBox`, 0xC0 bytes, `snowbox_init(size, half, alpha, fall, …, view, kind)`), a second set when there are two players: kind 0 with sizes 1500, 1500, 2000 and 3000 cm (`gp−0x3A18`, 2000, `gp−0x3A14`), half-size 3, alpha 1 and a fall of −200; kind 1 with size 2000, half-size 600, alpha 0.06 (`gp−0x3A10`) and a fall of −100, twice. The box: `+0x00` view, `+0x04` kind, `+0x08` the flake count, `+0x0C` the size, `+0x10` the gust strength, `+0x14` half a flake (cm), `+0x18` the alpha, `+0x1C` the fall, `+0x20` the offset (w 1), `+0x30` the gust's velocity, `+0x40` the one before, `+0x50` the box's matrix (the identity `0x4FEBA0` × (size, size, size, 1) by rows), `+0x90`/`+0x94` the gust's time left and length, `+0x98`–`+0xA0` three seeds (`rand_clock`), `+0xA4`–`+0xAC` the colour (1.0), `+0xB0` a first-gust flag (1). **Each tick** (`snowfall_tick`), per view, sixteen weather values from the camera's record (6 or 7; or the debug values at gp+0x1668 while gp+0x1664) — b0 … b15 = weather 0, 2, 8, 9, 1, 3, 6, 7, 11–18 through the getters (`0x2EE170` weather 0 × (1 − the record's shade fade `+0x24`), 0 while gp+0xA88; `0x2EE230` weather 2 × (1 − the fade); `0x2EE328` weather 8, 0 while gp+0xA88; the rest plain; the cameras' records keep the fade at `fx_views_init`'s 0; gp+0xA88 is set and cleared by the scripts' cue lists, `0x280610`, `0x2804D8`) — then each box (`snowbox_update`):
- kind 0 takes b8 (`+0x18`), the colour b9–b11, the flake count (int)(b0 × 500), the gust strength A = b1 × 500 and b4 (`+0x14`); kind 1 takes b12, the colour b13–b15, the count (int)(b2 × 6) and A = b3 × 250 (its half-size stays 600);
- the gust's time falls by 1/60 (1 / the game manager's rate); below 0 the velocity becomes the previous one and a new one is drawn from the effects' generator (gp+0xA24, four steps r1–r4): with i = (int)(b5 × 0.017453294 × 81.48733) & 0x1FF (degrees to 512ths of a turn), x = A × sine[i + 128] × (1 − b6) + b6 × (−A + 2A (r1 − 1)), y = A × sine[i] × (1 − b6) + b6 × (−A + 2A (r2 − 1)), z = b6 × (−A + 2A (r3 − 1)) (the 640-entry table `0x5049B8`, sin(k × 2π/512), `sine_table_fill` `0x392940`); its length and time (r4 − 1) × 4 + 1 s; on the first gust the previous velocity is the new one too;
- the offset moves by (velocity × (1 − f) + previous × f) / 60, f = time left / length, plus Z (`0x4FEB60`) × fall × b7 / 60, and wraps: an axis past +size/2 becomes (v/size − trunc(v/size)) × size − size, past −size/2 the same + size.

On the disc the weather layer is on 43 locations; most hold the defaults (no snow). Location 8 has three records: weather 0 at 0.1–0.3 (50–150 flakes a box), half-sizes 3–4 cm, gusts of 0.9–1.0 (450–500 cm/s) at 0° with turbulence 1 (0.7), falls × 1 (0.8), weather 8 0 (no kind-1 flakes) but 0.2 in one record (1). Locations 30–48 snow harder (weather 0 up to 3, half-sizes up to 9, kind-1 counts up to 30).

**The draw** (`snowfall_draw`, unless gp+0x144C): a render state from the default (`0x500E20`, zeros: ZTST GREATER) with Z writes off, layer 7, ALPHA_1 mode 5 ((Cs − Cd) × As + Cd; mode 7, Cs × As + Cd, while gp+0x1688, a debug toggle, 0), the depth-sorted bucket with key 0, texture 8 `sfal` (`gfx+0xF70`). The view's camera (`[gp−0x848]+0x84` → `+0x84`, the current view `+0x14`, its camera): the movement since the last frame (`+0x20`, the eye, less the view's last, kept at `SnowFall+0x40` + 0x10 × view, (0, 0, 0, 1) at first); the camera's matrix (`gfx` vtable `+0x11C`, world to view) with its translation row replaced by (0, 0, 0, 1); p = the view's forward (`+0x80`) × 0.6 (`gp−0x3A0C`) − 0.5 per axis. Each box of the view: **the follow** (`0x2E5158`): the offset less the movement, wrapped as above; then **`0x2E5300`** builds the routine's block: `+0x00` the offset × (1 / size), moved by one into [p − 0.5, p + 1.5] on each axis, less 1.5; `+0x10` the colour and alpha × 128; `+0x20` the count and the three seeds; `+0x30` p and `+0x14`; `+0x40` p + 1 and the size; `+0x50` the box's matrix × the camera's rotation; and hands it to the renderer (`gfx` vtable `+0x2AC` for kind 0, `0x380E50`; `+0x2B4` for kind 1, `0x381230`). Those set the state's kind to 5 and the sorted bucket (key 0), build the view matrices if not yet this frame (`0x37D4A8`), and send one packet: the block's matrix × the clip matrix (`gfx+0x5860`: x and y scales, z (f + n)/(f − n), −2fn/(f − n), w = view depth), (0, 0, 0, 0) and (1, 1, 0, 0) (the sprites' texture corners), the block, unpacked to VU1 (`UNPACK` 11 qwords at TOPS), then `MSCAL` 0 or 129.

**The flakes** (the kind-5 program `0x43B014`, [vu.md](../formats/vu.md); its constants from `0x364798`'s kind 5: VU 0 the viewport's scale, VU 1 its offset (z / 16), VU 2 the clip matrix's x and y scales; its GIF tags at VU 25 and 521, unpacked after the program: PRIM 0x56, a textured alpha-blended sprite with STQ, five registers ST, RGBAQ, XYZ2, ST, XYZ2). For each of the count's flakes, both routines take the next value of three random sequences, one per axis (each seeded by `RINIT` from a box seed, stepped once before the walk, then `RNEXT` once a flake: values in [1, 2)), add the block's start, and wrap each axis into [p, p + 1) by one (the sign flags of the sums, read four cycles later through an `ABS` into vf0 that stalls on them); the flake is that × the box's matrix: **a cube of a box's side, its centre 0.6 of a box ahead of the eye**, the same flakes each frame in the box's frame, which the box's offset carries with the wind and the fall. Each is a sprite from centre + h to centre − h, h = the clip matrix's (x, y) scales × the half-size (`+0x14`) × the viewport's scale / w: half its side the half-size in cm at its depth, (0, 0) of the texture at the corner right and up; Z the centre's. Its colour the block's × 128 as integers (the GS keeps the low byte). **Kind 0** (pair 0) skips a flake whose centre fails `CLIPw` (outside the frustum, nearer than the near plane or past the far). **Kind 1** (pair 129) clips nothing and fades: with d = the centre's clip z / size, its alpha × clamp(3.33 d, 0, 1) when the flake's left-over z is at least d, else × clamp(1 − 3.33 (d − 0.8), 0, 1) past d = 0.8. The routine sets that threshold to 0.3 (`loi 0.3` into vf13.z) before the walk, but the wrap's differences go to vf13.xyz, so the threshold is each flake's z less (p + 1) from the wrap's second test (in [−1, 1)): the large faint flakes fade in near the eye by a random margin. Kind 1's sprites are 12 m across at alpha 0.06–0.13: a haze moving with the wind. Ported: `ssx3_fx::snow`, `ssx3-game`'s `snow.rs`.

## Screen splashes (group 2)

Snow on the lens (`splash_new`, 0x1030 bytes, per view; on while gp+0x1174): 30 small drops and 30 big ones on the 640 × 480 screen. **Requests** (`splash_request` from the big landing puffs): within 450 cm of the camera, the pending count grows by (1 − d / 450) × clamp((km/h of the impact − 105) / 15, 0, 1) × 1.1. **Each tick** (`splash_tick`): the camera's speed (km/h); above 1000 (a cut) all drops clear; whole pending counts become drops at random screen points (`splash_spawn`: with chance 0.6 a cluster of 1–2 small ones, else one big one of size 6); big drops may drip small ones (chance 0.01, at most 2 each, while larger than 4). A camera cut clears the view's drops (`splash_clear_view`, from the camera at `0x15CCE0`, `0x15CD60`). Tunables at gp+0x1174–gp+0x11C0: 1, 1, 30, 24, 0.6, 0.01, 1, 3, 2, 450, 105, 1.0, 1.1, 1.5, 0.015, 50, 6, 9, 4, 6. The drops' motion and drawing (`0x2F2538`, `0x2F2958`, `0x2F2D58`, `0x2F3140`) are partly read: **a small drop** (0x3C bytes from `+0x1C`; `0x2F2538`, with the camera's km/h k) ages by 1/60; its velocity (words 5, 6) gains (U(−0.03, 0.03), U(−0.01, 0.04)) (gp+0x11C8…0x11D4) and, along the unit direction from the screen point gp+0x2548/0x254C (bss, set elsewhere) to the drop, clamp((k − 50) / 70, 0, 1) × U(0.02, 0.07); its half-sizes (words 3, 4) grow by U(−0.03, 0.07) each; the velocity is held to 6 pixels a tick and the drop moves by it × U(0, 1) per axis (gp+0x11EC, gp+0x11F0); it dies at the end of its life (word 8) or wholly off the 640 × 480 screen. **The draw** (`splash_draw` `0x2F3B50`, the object's draw, for the current view only, unless gp+0xA88): a 640 × 480 orthographic view (`gfx` vtable `+0xD4`), a render state on layer 8, the opaque bucket, ZTST ALWAYS without Z writes, ALPHA_1 mode 0; each small drop (`0x2F2958`) and big one (`0x2F3140`) through the renderer's sprite call (`+0x27C`) with the texture handle at `gfx+0x1058` (not identified: perhaps the frame itself, for a refraction) and a size by its age (1 − (age / life)²). Not ported.

## The sun, glows and lens flares (`LensFX`)

`lensfx_new` (0x6820 bytes, tag `LensFX`, the GameModule's `+0x1C`): per view up to 256 queued glows and a sun object with its flare set; it registers an after-frame callback with the renderer. The world's draw hands it the type-8 octree objects ([render.md](render.md)): `0x2E2CC0`, then each object (`0x2E2D20`), then `lensfx_objects_end`, which per view updates (`lensfx_view_update`) and draws (`lensfx_view_draw`).

**Visibility is read back from the depth buffer** (`lensfx_visibility`, the vtable's `+0x24`): after the frame (`lensfx_after_frame`), for the sun and each glow on screen, the GS's Z buffer over a small rectangle around it is transferred to memory and the fraction of pixels nearer than the point's depth is its visibility (when the rectangle is cut by the screen's edge, the fraction beyond half the area). A failed read keeps the last value.

- **The sun** (`sun_update`, from the camera's record): sun value 6 = −1 means no sun. Its direction is (cos az cos el, sin az cos el, sin el) from elevation (value 0) and azimuth (value 1) in degrees (107° and 16° when both are 0), placed at the far plane less 500 cm from the camera. On screen, a 16 × 16 test rectangle. **Drawn** (`sun_draw`): an additive sprite, texture 51 + value 6 (`sun1`, `sun2`), size value 8 pixels (320 when it's 1), colour values 2–4, alpha visibility × value 5. Location 1's sun: elevation 10.57°, azimuth 124.9°, RGB 0.9, intensity 0.9, `sun1`, flare 0.91, size 284.7.
- **Lens flares** (`sun_draw_flares`): nine sprites of texture 45 `lens` (a 2 × 2 atlas) along the line from the screen's centre through the sun, at centre + (sun − centre) × factor, size × 300 pixels, alpha × visibility × sun value 7 (`sun_flares_init`): (quadrant, factor, size) = (1, 1.3, 0.04), (3, 0.595, 0.035), (0, 0.5, 0.2), (2, 0.2, 0.025), (0, 0, 0.04), (0, −0.514, 0.07), (1, −0.401, 0.03), (3, −0.616, 0.04), (1, −1, 0.021). Their colours sit in `0x4FA580`… (filled at start-up, not traced).
- **Light glows** (`lensfx_glow_update`, `lensfx_glow_draw`): a halo on each type-8 object: its kind (flags `+0xC` & 0x70) 0x10 → texture 53 `shal`, 180 cm, tested 100 cm toward the camera; 0x20 → 54 `mhal`, 100 cm, tested at 80; 0x40 → `shal`, 350 cm, tested at 200. The test rectangle grows with nearness (up to 16 × 8 pixels); the sprite turns with its screen x (± 90°); its alpha is the measured visibility.

## Screen effects

**The screen transition** (the 0x84-byte object, group 3, per view; `transition_new`): fades over the whole screen. `transition_start(in, hold, out, …)` takes up to two wipe objects (in and out, drawn with an alpha) and can capture the screen into a 256 × 256 texture at the hold; callers include the reset to the path (`state_reset_enter`, `0x12F230`) and the data area's script code (`0x2760B0`, `0x2776A8`). Its clock (`transition_tick`) runs at 1/60 a tick, or from a sound or stream clock. **The draw** (`transition_draw`): alpha t / in during the fade in, 1 through the hold, then 1 − (t − in − hold) / out, as a full-screen 640 × 480 quad; **whenever alpha reaches 0.93, `wp_queries_restart` snaps every WorldPainter setting**, so changes of fog and light happen behind the cover. Four wipe slots of 0x64 bytes (`0x537CC0`, `transition_slot_alloc`); the wipe kinds (`0x2EB8D0`, `0x2EBAB0`, `0x2EBB48`) are skimmed.

**`cCutSceneTransitionMan`** (group 3): eases the renderer's screen window (`gfx` vtable `+0x154`/`+0x14C`: a mode and four floats) from where it is to (1, 0.125, 0.75, 0.75, 0.63) or, in mode 2, (2, 0, 1, 0.75, 0.63) over a duration, and back (`cutscene_trans_tick`, `cutscene_trans_targets`): presumably the cutscenes' letterbox. Started from script code (`0x2760B0`, `0x277560`, `0x277930`), the overlays and the GameModule.

**`VisualEffectsMan`** (`vfx_man_new`, group 3 through a wrapper): seventeen toggle objects named for the debug menu (`RenderToggles`, `VisualEffectsTest`, `LightGlow`, `Plants`, `DepthFog`, `HeightFog`, `DetailSystem`, `ScreenTint`, `Shadow`, `SnowSurface`, `BoardTrail`, `Flags`, `PowerUpFXToggles`, `SnowfallToggles`, `SplashToggles`, `Tube`, `PathArrow`). Its tick (`vfx_man_tick`) runs each toggle's tick (most are empty; `Plants`, `ScreenTint`, `Tube`, `RenderToggles` and `VisualEffectsTest` have the render area's) and applies the view settings per view; its draw runs each toggle's draw (`ScreenTint`'s `0x390A70`, `Tube`'s, and `VisualEffectsTest`'s, the WorldPainter's debug view). Its base (`vfx_man_base_init`) also gives the renderer its effect textures: 46 `spec`, 49 `pspc`, 47 `rim_`, 68 `gltr`, and 48 `glow`, 55 `btrl` to globals. **`AIVisualEffectsMan`** (group 6) holds one object, `Avalanche`, whose tick and draw are `slides_update` and `slides_draw` ([scripts.md](scripts.md)).

## Real-time lighting

Each world instance the renderer draws gets a light set (`rtl_instance_lights`, from the renderer's `0x37DD78` via `0x2F4E70`; the list is built at load, `rtl_new`, with tag `RTLOverlapList`). Records for 32 instances (hashed by id, the least recently used replaced) are rebuilt when an instance is new or has moved more than 10 cm: the base set is the WorldPainter Lighting setting's named light set at the instance (looked up by name in the light manager at `0x5041F8`, else the default gp+0x12EC; an override name from script code, `0x2EF0A0`), and the four strongest point lights overlapping a 2000 cm box around it are added (`rtl_pick_lights`: lights of type 6 sorted by strength, `0x2F5A58`, whose falloff tables at `0x487660`/`0x487680` the decompiler loses). The rider's near-instance refresh (`0x122088`, [main.md](main.md) phase 1) picks lights the same way.

**`rtl_instance_lights` in full** (`0x2F5128`, read 2026-10-08 with `0x2F4E70`, `0x2F5818`, `0x2F5798`, `0x2F56F8`, `0x2F56C0`; arguments: the rtl, the instance, a flag). A record is 0x180 bytes (32 at `rtl+0x210`, the count used at `+0x3290`): `+0x00` the instance's id (`+0x78`), `+0x04` the frame it was last asked for (`[gp+0x2AF4]+0x18`), `+0x10` the set drawn with (ten qwords, what it returns), `+0xB0` where it was lit, `+0xC0` its overlap box, `+0xD0` the base set, `+0x170`/`+0x174` its hash list. The record is found by id, or taken (the next of the 32 while any is unused, then the least recently used, `0x2F56F8`) and linked in; its `+0x04` = the frame. The place is the instance's `+0x40` (its matrix's translation), or, when it has a world object (`+0x0C`), its model object 0's matrix now (`instance_object_matrix`). **When it is rebuilt:** a new record always (base set fetched); a kept one only when the flag is set and the place is more than 10 cm from `+0xB0` (the base set fetched again past 500 cm); otherwise the record's set is returned as it is. **The flag** (`0x2F4E70`) is the instance's `+0x08` bit 12: the entry's flag 0x1000 (the instance link copies the entry's high half down, [scripts.md](scripts.md)); on the disc 27 of the 324 lit instances have it. Rebuilding: `+0xB0` = the place; the record's box is its own while the box's owner is still this id (else `rtl_box_take`, 8 boxes shared by the 32 records), and is rebuilt (place ± 1000 cm on x, y and z; the octree walk `0x330F18` gathers the objects in it into the box's near set) when new or when the place is not strictly inside it; the base set, when fetched, is the WorldPainter query at the place's (x, y) as above (or, while gp+0xA8C, `0x2EE020`'s set); the set = the base set; then `rtl_add_lights(rtl, place, the box's near set, set, 4)` (`0x2F5818`): the four strongest picked, each added as `lightset_add_world_light` adds a rider's ([render.md](render.md), *Light sets*). So the lights are folded into the set's ten coefficients, and the kind-3 program's light routine 279 evaluates them with the rest: there is no per-light work on VU1 (checked in the listing: routine 279 reads VU 15–24 and the 3 × 3 only). The boxes only cache the near set: any light reaching the place has it inside its own box (on the disc, at every lit instance), so it meets the record's box. Ported: `ssx3_fx::instance_light` (the records, the LRU, the rebuild rule) and `ssx3-game`'s `instance_light.rs` (per drawn instance, its materials its own; with every location loaded the port often has more than 32 in view, so its records turn over each frame, [deviations](../deviations.md), *Model lighting*).

## Open questions

- The ground-colour combination in `0x2ED848` (which channel is which, the scale at `0x4FA500`) and the colours of the anger slots and the flare elements (bss, filled by the static initialiser `0x2F68B0`, partly read).
- The ghosts' draw (`fx_trick_glow_draw`).
- `C+0x274`, `C+0x3FC` (who sets them: `0x137138` for the latter) and what the shade fade does beyond the light set.
- The splash drops' motion and look.
- Verify in PCSX2: the spark colours (blue-white to red; magenta while boosting), the boost ribbons' colour by trick level, the beam's events, breath only below 20 (weather value 5).

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2DC8B0` | `fx_wake_init` | read | The wake's lines and vertices; reset. |
| `0x2DCC50` | `fx_wake_reset` | read | Player or AI sizes and life; each line's v and its fan's fall. |
| `0x2DCDE0` | `fx_wake_step` | read | Ages and moves the segments; the emitter's terms, start, run and stop. |
| `0x2DDD80` | `fx_wake_add_segment` | read | A new head segment: phase, ground colour, u. |
| `0x2DDA58` | `fx_wake_set_head` | read | `(spray, wake, P)`: the head's fan, velocity, point and alpha. |
| `0x2DD7E0` | `fx_wake_draw` | read | The render state; the line-pair strips with the fade, texture `wake`. |
| `0x2DE090` | — | skim | Clears the wake's frame. |
| `0x2D15D8`, `0x2D1650` | `fx_noise1d`, `fx_noise_fractal` | read | Table noise; its octave sum. |
| `0x2DA0B8` | `fx_sparks_init` | read | Dust emitter and record, sparks block. |
| `0x2DA7A0` | `fx_sparks_reset` | read | Flags off; render states with texture `sprk`. |
| `0x2DA8F0` | `fx_sparks_step` | read | Sparks, flashes and dust by surface, speed and grinding. |
| `0x2DB1A0` | `fx_sparks_draw` | read | Dust ring, sparks, three flashes. |
| `0x2F7790` | — | skim | An emitter block's constructor (also the particle system's). |
| `0x2E7F10` | `fx_trail_init` | read | Six strips of 54 vertices. |
| `0x2E8288` | `fx_trail_reset` | read | State, u and v. |
| `0x2E8510` | `fx_trail_on_snow` | read | Whether the board marks the snow, and the depth by surface. |
| `0x2E8418` | `fx_trail_section_due` | read | Distance or turn since the last section; cooldown. |
| `0x2E8660` | `fx_trail_step` | read | Corners, travel, profile, colour, the head's fold, starts and stops, sections (above). |
| `0x2EA260` | `fx_trails_draw` | read | Up to 16 trails to the renderer. |
| `0x2EA1A8` | — | skim | The trails' draw for the other caller (`0x1119F8`). |
| `0x2E6048` | `fx_boost_streamer_init` | read | Ring of 20. |
| `0x2E6368` | — | read | Its reset: texture 57, the travel's side (1, 0, 0), the rings empty, the hands' most 20 or 18. |
| `0x2E63E0` | `fx_boost_streamer_step` | read | On/off, texture by trick level, length, width, the hands' ring; then the board's. |
| `0x2E6930` | `boost_board_ring` | read | The board's ring: a section across the board's corners each tick, trimmed to the length (the press's anim id picks the end). |
| `0x2E7738` | `fx_boost_streamer_draw` | read | The render state; the hands' two strips (`gfx_draw_strip`) and the board's (`gfx_strip_begin` `0x379DA0`, `0x379F70`). |
| `0x2EA808`, `0x2EAAE8` | `fx_trick_glow_init`, — | skim | Init, reset. |
| `0x2EAAF8` | `fx_trick_glow_step` | read | Model glow ×2; board outlines in the air. |
| `0x2EAEC0` | `fx_trick_glow_draw` | read | The ghosts' hull (above). |
| `0x2EF0D8`, `0x2EF3C8` | `fx_air_streamer_init`, — | read | Init (the rider's vtables, the ring: 800 bytes); reset (the most 25 or 18). |
| `0x2EF3F8` | `fx_air_streamer_step` | read | The board's ribbon in the air. |
| `0x2EF678` | `fx_air_streamer_draw` | read | The render state, plain or trick-boosted; two strips (`gfx_draw_strip`). |
| `0x2D4618`, `0x2D4908` | `fx_anger_init`, — | skim | Init, reset. |
| `0x2D4930` | `fx_anger_step` | read | Per view: aggression, colour, fade, flicker. |
| `0x2D4D70` | `fx_anger_draw` | skim | Draws the glow. |
| `0x2E33A8` | `fx_beam_init` | skim | Init. |
| `0x2E3658` | `fx_beam_reset` | read | The two colours. |
| `0x2E3700` | `fx_beam_step` | read | The pulse. |
| `0x2E3820` | `fx_beam_draw` | read | When shown; the strip. |
| `0x2DE1D0` | `fx_spray_init` | read | Ten emitters, ten records, the bone list. |
| `0x2DF648` | `fx_spray_step` | read | Measures; landings; runs the sub-emitters. |
| `0x2DF1F8` | `fx_spray_find_bones` | read | The 30 body bones by name (`0x310970`). |
| `0x2DF0D8` | `fx_spray_reset` | read | Puff alpha 0.5, the timers and the colour; the player's records again if `C+0x870` changed sign; `0x2E2278`. |
| `0x2DF170` | `fx_spray_setup_rings` | read | `dynemitter_setup` (the coloured emitter's vtable `0x492A40` `+0x1C`) of each ring from its record. |
| `0x2E23E0` | `fx_spray_player_records` | read | `+0x124` = `C+0x870` ≥ 0; the landing puffs' sizes by it; their rings set up again. |
| `0x2E2278` | `fx_spray_lod` | read | Which emitters run (`+0x174`) by `C+0x898` and `+0x124`. |
| `0x2DE0C0` | `fx_spray_jitter` | read | A point on the board: ± 55 cm along it toward the press, ± 10 across. |
| `0x2C2C40` | `surfaces_build` | read (words 18–35) | The nineteen surface records: a loop of defaults, then every word of every record written again. |
| `0x2DFFE0` | `fx_spray_carve` | read | Carve and skid spray; non-landing bursts. |
| `0x2E0C10` | `fx_spray_powder_plume` | read | Emitter 0. |
| `0x2DFBB0` | `fx_spray_dust` | read | Emitter 3. |
| `0x2E0E48` | `fx_spray_breath` | read | Emitter 4. |
| `0x2E12C0` | `fx_spray_landing_puffs` | read | Landing puffs (emitters 5, 6), camera splashes, body-snow timer. |
| `0x2E17A8` | `fx_spray_side_curtain` | read | Side curtain (emitter 7). |
| `0x2E1C98` | `fx_spray_board_clumps` | read | Emitter 8. |
| `0x2E1F88` | `fx_spray_body_snow` | read | Emitter 9. |
| `0x2E2108` | `fx_spray_request_puff` | read | A puff request (also from `0x111AA0`). |
| `0x2E21F8` | `fx_spray_draw` | read | The rings, while `C+0xB18`: those on with live slots, layer 7. |
| `0x2F0BB0`, `0x2F0E70` | `fx_punch_glow_init`, — | skim | Init, reset. |
| `0x2F0E78` | `fx_punch_glow_step` | read | Sparkles at the fist. |
| `0x2F1238` | `fx_punch_glow_draw` | skim | Draws them. |
| `0x2F5F60` | `fx_cheat_init` | skim | Init. |
| `0x2F6240` | `fx_cheat_step` | read | The code's effect on the rider. |
| `0x2F6638` | `fx_cheat_read_code` | read | The sequence. |
| `0x2F67F0` | `fx_cheat_report_action` | read | An action (0 boost press, 1 rail jump, 2 jump to target) to bits 0x10, 0x20, 0x40. |
| `0x2F6850`, `0x2F6860`, `0x2F6218` | — | read | Clear, read the action bits; clear the state. |
| `0x2F6780`, `0x2F67B8` | — | read | Save, restore the state through a stream. |
| `0x2F6630`, `0x2F6210` | — | read | Empty. |
| `0x2F1730` | `fx_attached_emitters_step` | read | Phase 12: each attached emitter. |
| `0x2F1578` | `fx_attached_emitters_new` | skim | From `rider_construct`. |
| `0x2F1600`, `0x2F14F8`, `0x2F1538`, `0x2F15B8`, `0x2F1668` | — | skim | The emitter types (`AttachedEmitterTypeData`), their load and free. |
| `0x2F1490`, `0x2F14D0` | — | skim | A dynamic emitter's construct and destroy. |
| `0x2F1E58` | `fx_attached_emitter_add` | skim | Adds one (`cAttachedDynamicEmitter`). |
| `0x2F1F40`, `0x2F1DB0`, `0x2F1FF0` | — | skim | Remove one; draw them; the bones by name. |
| `0x2F1718`, `0x2F1728` | — | skim | Small accessors. |
| `0x2ECCA0` | `fx_outfit_emitters_step` | read | Phase 12: sync when dirty. |
| `0x2EC9E0` | `fx_outfit_emitters_sync` | read | The outfit's parts to attached emitters. |
| `0x2EC8E8`, `0x2EC950` | — | skim | Find or add one. |
| `0x2EC708`, `0x2EC790`, `0x2EC6F8`, `0x2EC818`, `0x2EC850` | — | skim | The outfit-emitter object: init (rider, front end), clear, destroy. |
| `0x2DCAC8`, `0x2DEEF0`, `0x2E34F8`, `0x2E61E8`, `0x2E8118`, `0x2EA988`, `0x2EF258`, `0x2F0D10`, `0x2F60B0` | — | skim | The effects' destructors. |
| `0x2F77E0`–`0x2F78D0` (7) | — | skim | Thunks to the effects' resets. |
| `0x2ECD70` | `fx_views_init` | read | The eight view records' queries and colours. |
| `0x2ECCC8` | — | skim | Frees them (GameModule's leave). |
| `0x2ED1B8` | `fx_view_step` | read | Phase 9: queries, location, shade, ground colour, light set. |
| `0x2ED848` | `fx_patch_colour_sample` | read | A terrain patch's lit colour at (s, t): (T − L) × 2 L.a × (0.55, 0.535, 0.55), alpha 0.5; and that over T (also from `slide_precompute`). |
| `0x2ECEF8` | `fx_ground_colour_ease` | read | The record's two colours toward a sample by 0.9 (gp−0x3980), or all the way when the snap flag is passed. |
| `0x2ED060`, `0x2EDC28` | — | skim | The ground colour from the air (the landing's patch); a colour's brightness. |
| `0x2EDCE0`, `0x2EDCF8`, `0x2EDD38` | `fx_view_lightset`, `irradiance_cache_name`, `irradiance_by_name_cached` | read | The record's light set (`+0x50`); a name to a set of the light manager `0x5041F8` (the default for an empty name, 0 for an unknown one, cached in the name). |
| `0x2EDC28` | `fx_colour_brightness` | read | An (A, R, G, B) colour's luma through the curve 0 → 0.1, 1 ← 0.45, power 0.60011756 between. |
| `0x2EE040`, `0x2EE068`, `0x2EE090`, `0x2EEE10`, `0x2EEE68`, `0x2EEEC0`, `0x2EED18`, `0x2EECD0` | `fx_view_lighting_set0`–`2`, `fx_view_lighting_name0`–`2`, `fx_view_lighting_value0`, `_value1` | read | The view's Lighting setting: its first three names as sets, the names (or gp+0x2540 while gp+0xA8C), its two values. |
| `0x2EE020`–`0x2EE0B8` (5) | — | skim | The lighting entry sets. |
| `0x2EDD98`–`0x2EF000` (≈60) | — | read | The setting getters (table above). |
| `0x2EE418` | `fx_view_temperature` | read | Weather value 5 (the breath's T; the name is a guess). |
| `0x2EF090`, `0x2EF0A0` | — | read | Set gp+0xA84 (and gp+0x136C); a light-set name override (gp+0x2540, gp+0xA8C); from script code. |
| `0x2EFDC8` | `vfx_view_settings_apply` | read | A view's settings to globals and the renderer. |
| `0x2E5648` | `snowfall_new` | read | The boxes. |
| `0x2E5AC8` | `snowfall_tick` | read | The weather block per view; each box. |
| `0x2E4AB0` | `snowbox_init` | read | A box. |
| `0x2E4C78` | `snowbox_update` | read | Count, colour, gusts, fall, wrap. |
| `0x2E5D30` | `snowfall_draw` | read | Follow the camera; draw each box. |
| `0x2E5158` | `snowbox_follow` | read | The box less the camera's movement, wrapped. |
| `0x2E5300` | `snowbox_draw` | read | The routine's block: the start, colour, seeds, window, matrix; to the renderer by kind. |
| `0x2E5A40`, `0x2E5FF0`, `0x2E4C38`, `0x2E4C50`, `0x2F4058` | — | skim | Destroy; small box accessors; the camera's weather hand-off. |
| `0x2F3278` | `splash_new` | read | 30 small, 30 big drops. |
| `0x2F3708` | `splash_tick` | read | Camera speed, spawn, update, drip. |
| `0x2F3538` | `splash_spawn` | read | Pending drops onto the screen. |
| `0x2F3E40`, `0x2F3F88` | `splash_request`, `splash_request_view` | read | An impact near the camera. |
| `0x2F3ED0` | `splash_clear_view` | read | A camera cut. |
| `0x2F3340`, `0x2F3368`, `0x2F34D0`, `0x2F36F0` | — | skim | Destroy; a cluster; a big drop; reset. |
| `0x2F3B50` | `splash_draw` | read | The current view's drops on a 640 × 480 orthographic view, layer 8. |
| `0x2F2538`, `0x2F2958` | `splash_small_tick`, `splash_small_draw` | read | A small drop's motion and death; its sprite. |
| `0x2F2D58`, `0x2F3140` | — | skim | A big drop's motion and sprite. |
| `0x2F22B0`–`0x2F3140` (8) | — | skim | The small and big drops: init, start, update, draw. |
| `0x2EC108` | `lensfx_new` | read | The object. |
| `0x2EC140`, `0x2EC178` | — | skim | Constructor, destructor. |
| `0x2E2B40` | `lensfx_base_construct` | read | Glow queues, sun objects, the after-frame callback. |
| `0x2EC1A0` | `lensfx_visibility` | read | The Z-buffer read-back test. |
| `0x2E2E58` | `lensfx_after_frame` | read | Visibility for the sun and each glow. |
| `0x2E2E38` | — | skim | The callback's thunk. |
| `0x2E32A0`, `0x2E3390` | — | read | Begin (push an additive state), end (pop); not Ghidra functions. |
| `0x2E2CC0`, `0x2E2CD0`, `0x2E2D20` | — | skim | Queue the type-8 objects. |
| `0x2E2DF8` | `lensfx_objects_end` | read | Per view: update, draw. |
| `0x2E3060` | `lensfx_view_update` | read | Viewport, camera; the sun; each glow. |
| `0x2E31A0` | `lensfx_view_draw` | read | Glows, then the sun. |
| `0x2E2828` | `lensfx_glow_update` | read | Project, test rectangle, depth. |
| `0x2E2590` | `lensfx_glow_draw` | read | The halo sprite. |
| `0x2E2588`, `0x2E2D88`, `0x2E2510` | — | skim | Empty init; destroy; a streaming hook (`0x3ACD80`). |
| `0x2F40A8` | — | skim | A sun object: init, flares. |
| `0x2F4108` | `sun_flares_init` | read | The nine flare elements. |
| `0x2F4AE0` | `sun_update` | read | Direction, placement, test rectangle. |
| `0x2F4730` | `sun_draw` | read | The sun sprite. |
| `0x2F43B8` | `sun_draw_flares` | read | The flares. |
| `0x2E3F50` | `transition_new` | read | The screen transition. |
| `0x2E4098` | `transition_start` | read | In, hold, out, wipes, capture. |
| `0x2E43F0` | `transition_tick` | read | The clock; capture. |
| `0x2E4510` | `transition_draw` | read | Alpha, the quad, the WorldPainter snap. |
| `0x2E42A0`, `0x2E41F0`, `0x2E4218`, `0x2E4268`, `0x2E4360`, `0x2E43A0`, `0x2E48C0`, `0x2E4988`, `0x2E3FF8` | — | skim | Stop; start variants; small setters; the data-driven start and stop; destroy. |
| `0x2E4A10` | `transition_slot_alloc` | read | Takes one of the four wipe slots. |
| `0x2E49B8`, `0x2E49D8`, `0x2E4A58`, `0x2E4A98` | — | read | Capture pending; clear the slots; free one; the base wipe. |
| `0x2EB618`–`0x2EBD88` (9) | — | skim | The wipe kinds and their drawing. |
| `0x2EA398` | `cutscene_trans_new` | read | `cCutSceneTransitionMan`'s constructor. |
| `0x2EA628` | `cutscene_trans_tick` | read | Eases the screen window. |
| `0x2EA750` | `cutscene_trans_targets` | read | Current and target windows. |
| `0x2EA3E0` | `cutscene_trans_start_out` | read | Start back, keeping progress. |
| `0x2EA4A8`, `0x2EA548`, `0x2EA588`, `0x2EA5E0` | — | skim | Start in; stop; restart; pause. |
| `0x2F0238`, `0x2F0270` | `vfx_man_new`, `vfx_man_construct` | read | The manager and its seventeen toggles. |
| `0x2EFCC0` | `vfx_man_base_init` | read | Base; effect textures for the renderer: `gfx+0x24` = 46 (`spec`, the environment map: [render.md](render.md), *The environment pass*), `+0x44` = 49 (`pspc`), `+0x84` = 47 (`rim_`), `+0x64` = 68 (`gltr`). |
| `0x2F07C0`, `0x2F09F8` | `vfx_man_tick`, `vfx_man_draw` | read | Toggles; the view settings. |
| `0x2F0548` | — | skim | Destructor. |
| `0x2F00B8`, `0x2F00F0` | `aivfx_man_new`, `aivfx_man_construct` | read | `AIVisualEffectsMan` and its `Avalanche` object. |
| `0x2F0090`, `0x2F0160`, `0x2F01D8`, `0x2F0208` | — | skim | Base; destroy; tick and draw (the slides). |
| `0x2F7B98`–`0x2F8008` (≈25) | — | skim | The toggles' destructors and the slides object's. |
| `0x2F7948`, `0x2F7950`, `0x2F7958` | — | read | Empty methods. |
| `0x2F7908`, `0x2F7918`, `0x2F7960` | — | skim | A race-state test; a destructor; the slides object's reset. |
| `0x2F4EA8` | `rtl_new` | read | Overlap lists and a lighting query. |
| `0x2F4FC0` | `rtl_overlap_list_init` | read | Lists and records. |
| `0x2F5128` | `rtl_instance_lights` | read | An instance's light set: its record found or taken, rebuilt when new or (flag) moved 10 cm (the paragraph above). Ported: `ssx3_fx::instance_light`. |
| `0x2F5890` | `rtl_pick_lights` | read | The n strongest lights (2026-10-08): of the near set's third list (`+0x210` count, `+0x214`: objects of type 6 at `+0x08`), each light whose strength beats the weakest kept (0 until n are kept), inserted in order, strongest first, before any as strong. |
| `0x2F5A58`, `0x2F5E90` | `rtl_light_strength`, `rtl_light_geometry` | read | A light's strength at a point for picking (2026-10-08): a directional light its weight (`+0x18`); a spot or point its weight × the falloff × the intensity × the range fade (× the cone for a spot) as `lightset_add_world_light` ([render.md](render.md), *Light sets*) but unclamped; an ambient light 0. The disassembly read; the decompile loses the floats and the cone's jump tables (`0x487660`, `0x487680`: the powers 0–4). |
| `0x332880` | `world_collect_near` | partly read | The near set (`Rider+0x860`, from `rider_tick_begin`): for each loaded octree whose box meets the query box, the instances (`octree_collect_instances`), the objects whose box (`+0x158`–`+0x16C`) overlaps it (list 2, at most 64) and every object of each visited node's `+0x28` chain (list 3, at most 512: the lights); children through `0x340888`, a whole node through `0x33B210`. |
| `0x2F4E70` | `rtl_instance_lights_hook` | read | The renderer's hook (2026-10-08): `rtl_instance_lights(the GameModule's rtl (`[gp−0x848]+0x84` → `+0x90`), instance, instance `+0x08` bit 12)`. |
| `0x2F5818` | `rtl_add_lights` | read | (rtl, position, near set, set, n) (2026-10-08): `rtl_pick_lights` of n into 32 stack slots, then `lightset_add_world_light(set, position, light)` for each non-null of the n. Ported: `ssx3_fx::instance_light::add_lights`. |
| `0x2F56F8` | `rtl_record_lru` | read | The least recently used of the 32 records (2026-10-08): the first whose `+0x04` is below all before it (starting from the frame + 1), unlinked from its hash list (`+0x170` next, `+0x174` previous; the head at `rtl+0x3210` + 4 × (id >> 8 & 0x1F)). |
| `0x2F5798` | `rtl_box_take` | read | An overlap box for a record (2026-10-08): of the 8 at `rtl+0x10` (0x40 bytes: `+0x00` owner id, −1 free; `+0x04` frame; `+0x10`, `+0x20` min and max; `+0x30` its near set), the first free, else the least recently used. |
| `0x2F56C0` | `rtl_boxes_clear` | read | All 8 boxes' owners to −1 (2026-10-08; on a location's unload, [loading.md](loading.md)). |
| `0x2F4F58`, `0x2F50D8`, `0x2F5E90` | — | skim | Free; clear on unload; distance. |
| `0x2F68B0` | — | partly read | The area's static initialiser: WorldPainter defaults and type words (its own copies), anger colours, the beam's rate, 64 slide dust emitters (`0x370FF8`). |
| `0x2F6870` | — | skim | A varargs stub. |
| `0x2DC4D8` | — | skim | Draws the type-7 effects manager's list (`0x2DBCC0`, [render.md](render.md)) as GS strips. |
