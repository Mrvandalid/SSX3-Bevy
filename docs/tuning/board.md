# Board physics: tuning values

The board model is `ssx3_rider::board` (PLAN.md §4, Phase 4 step 1). Since 2026-10-04 its ground forces, turn, speed cap and flight are **transcribed from the game's code** (`docs/code/physics.md`), with the game's surface records and curves in `ssx3_rider::surface`; the measurements below are their check. The rest (following the ground, landing, walls, the ollie, the start, boost, rails) is still the port's own, in `board::Tuning`: measured on 2026-10-04 in the retail PAL game running in PCSX2 (§2) where it says so, guesses elsewhere.

Units: centimetres, seconds, cm/s. Timing is in seconds or 60 Hz logic ticks, never frames (§2: the game draws at 50 Hz but steps at 60).

## Contents
1. Values
2. How it was measured
3. The rider's state in RAM (PAL 1.0)
4. Autopilot baseline
5. Tricks (guesses)
6. Rails (guesses)
7. Open
8. Rider stats

## 1. Values

| Field | Default | Status | Evidence |
|---|---|---|---|
| `gravity_rise`, `gravity_fall` | 850, 1,900 cm/s² | **code** (`air_substep`: 14.1667 and 31.6667 cm/s per tick) | measured 14.2 and 31.7 cm/s per tick: 2,169 of 2,172 rising ticks and 8,205 of 8,208 falling ones in a race |
| `air_drag` | 0.2 /s | **code** (1/300 of the horizontal velocity per tick) | measured: the median ratio of horizontal speed over an air tick is 0.996667 in 5,742 air ticks of a race and 189 of the ollie runs, exactly 1 − 1/300 |
| ground forces | — | **code** (`ride_ground_step`) | gravity 1,300.85 cm/s² on snow, against the measured slope pull of 1,270 (a fit with drag 4.8e-5 × v²); the friction curve gives 260 cm/s² at 80 km/h against the fit's 240 |
| speed cap | 2,207 cm/s on snow | **code** (`rider_speed_cap`, a new career's speed stat 1/11) | measured with no input: 22.07–22.18 m/s; after a drop the cap falls 3% of the gap a tick (1.8 /s), measured ~2.2 /s |
| `speed_cap` | 3,333.3 cm/s | **measured**, and the code's air cap | an AI rider spent 44 s of a 202 s race at exactly 3,333 cm/s (120 km/h); a falling player stops there too |
| brake | — | **code** (`ground_friction`: 4·w² × speed, w the smoothed brake) | measured: full brake 21.6 → 3 m/s in 1.1 s, 22.3 → 2.5 m/s in 1.5 s, hardest at first |
| turn | — | **code** (the heading turns toward the travel, offset by the lean; the edge and side grip turn the travel) | measured: full lock ~2.1 rad/s at 20–22 m/s with the board ~11° inside the travel; the transcription gives 2.08 rad/s and 11.5° (`board::tests`). A held full-lock carve cost 5–9 m/s² beyond the slope model; the transcription, 3–6 |
| `start_speed` | 585 cm/s | **measured** | speed in the first tick out of the gate (424 in another run) |
| start | 555.6 cm/s off the gate, then 2 /s × (1,416.7 − v) along the race line below 51 km/h | **code** (the gate, state 6, and `ground_push`'s gap term, `docs/code/physics.md`) | the fit below was that push; it never stopped after the start, the slow-down measured was braking, which stops it. Measured (fit): 2.2 /s × (1,330 − v), for 2 s | after the gate, ~16 m/s² extra on flat snow, fading by 13 m/s; a later slow-down to 7 m/s got no such push, so it belongs to the start |
| ollie | — | **code** (`rider_ollie`: kick = crouch² × (361.2 + 0.357 × speed, at most 708.4 from 35 km/h), within [361.2, 708.4] cm/s, along the normal tipped forward by 0.2; × 0.694–1 by the time since touching down) | measured from near the gate: taps held 3 and 15 ticks kicked +323 and +359 cm/s (the floor, 361, upward 354), a 1 s hold +572 and a 2 s one +601 (a full crouch at ~600 cm/s gives ~575) |
| `spin_rate` | 0 | **measured** | the stick in the air, also held from the crouch through the takeoff (a pre-wind), turned the rider record's travel direction under 2°/s: **spins don't turn the physics**. They turn the drawn rider, in `ssx3_rider::trick` |
| tuck | — | **code** and the control map (`CruiseCrouch` = the stick forward) | the crouch (`Rider+0x220`) follows the stick forward (and is full while an ollie charges): it pushes 56.4 cm/s², raises the cap to 84 km/h and turns the board less. The measurement saw no change holding the stick forward; read against the code, that run's input probably didn't reach it |
| boost | — | **code** (`rider_boost`: a strength of 1, 0.625 or 0.25 picked from the meter as the button goes down; it raises the speed cap 1–3 levels, to 99.45 km/h at full, and thrusts only when riding nearly straight, at most ~64 cm/s²; the meter drains 0.0015 a tick) | measured: boosting, the speed rose to 2,763–2,768 cm/s and held there, exactly the full boost's cap (2,763). An earlier reading of "+7 m/s² to 32.4 m/s" was taken on a steep stretch; let go, the excess decays as the cap falls (3% a tick, 1.8 /s; measured 2.1) |
| ground | — | **code** (the spring, `docs/code/physics.md` steps 2–12: the board rides on it, h between about −1.8 and +0.6 cm on snow as in the RAM snapshots, and leaves the ground more than P[4] above it, 2.7 cm on snow, 30–40 cm on powder) | the port's ground following (a 3 cm stick and a 35° bend limit) is gone; on the patch grid the game uses (9 × 9 quads) Snow Jam's autopilot leaves the ground 87 times against 46 |
| `stick` | 3 cm | guess | the crash tumble's landing only: riding touches down by the game's contact test (`air_touchdown`, `air_contact`: the first hit up a ±200 cm segment along the rider's drawn up at or above the posed board bone, moving into it; no slope limit) |
| landing | — | **code** (`air_touchdown`: the surface takes away its share of the speed into the ground, all of it on snow, 64% and 50% on powder with what's left capped at ~1,450–1,475 cm/s; none is given back) | measured: three clean landings seemed to keep 11–19% of the speed into the ground; read against the code, that was the spring settling |
| `land_min_nz`, `body_*` | | guess | structural: the port's one body sphere, now only a stand-in without the animation bank; with it the body is the game's sphere tree (`RiderSphereTree`, its two colliding spheres, `lowerspine` 25 cm and `head` 20, on the posed skeleton; `docs/code/crash.md` `0x32A4F0`); its response is the game's (`0x13F488`, `0x13AA48`: pushed out 1.1 × the depth, the speed into the wall replaced by a bounce of max(5%, 27.8 cm/s), a wall leaning over taken square to the ground); `land_min_nz` now only tells a bank the board could land on from a wall the body hits, and the tumble's landing |

**What the model changed into:** SSX 3 is speed-capped arcade physics, not a drag equilibrium. Gravity is asymmetric in the air (floaty up, fast down). On the ground the pull down the slope (1,270) is weaker than falling gravity, drag is small, and the cap does most of the limiting. A flat-ground ollie at 600 cm/s rises 2.1 m and lands after 1.2 s.

## 2. How it was measured

- **Tools:** `ssx3-probe` (crate `crates/ssx3-probe`) talks to PCSX2 over PINE (`EnablePINE = true` in `PCSX2.ini`, slot 28011). `dump`, `find` (three dumps 0.5 s apart; positions that moved like a rider), `burst` + `correlate` (every float in RAM scored against the speed worked out from a position), `log` (polls ranges and writes a row whenever they change), `run` (plays a script of key presses timed by the game's tick counter and logs every tick), `trace` (a row a tick for `ride-trace`, reading only; with the save state beside it, §3).
- **Input:** a PCSX2 input profile `SSX3-Keyboard` (in `Documents/PCSX2/inputprofiles/`, selected by `InputProfileName` in `gamesettings/SLES-51697_CE942B2A.ini`) adds keyboard keys beside the controller's buttons; `run` presses them only while PCSX2 is the foreground window. Edit the per-game file only while PCSX2 is closed: it rewrites the file on shutdown.
- **Timing:** a counter at `0x4509cc` goes up by one per logic step, 60 per second, while another (`0x44c068`) counts the 50 Hz display. Rider positions change 121 times in 2 s: the game steps at 60 Hz on PAL, like the port.
- **Runs:** your normal race on Snow Jam (course 8, Peak 1) with an AI rider's record logged for 202 s; then scripted runs as Zoe (all stats 1.0, no save loaded): coasting from the gate, short alternating full-lock turns, ollies held 3–120 ticks, braking. Scripts are in `reference/scripts/` and logs in `reference/ram/` (both gitignored); `reference/analyse_*.py` reduce them.
- **The start gate:** Snow Jam's riders start at (−131,865, 13,858, −228,771), exactly where race-line piece 3 begins (3,535 m to the finish). The pieces before it (≈530 m) are a lead-in, so `line::course` currently starts riders too early.

## 3. The rider's state in RAM (PAL 1.0)

Every rider has a record with the same layout; offsets are from its position field.

| Offset | Content |
|---|---|
| −0x30 | side vector (x, y, z, 0) |
| −0x20 | forward vector, along the travel direction |
| −0x10 | up vector (the board's normal) |
| 0 | position (x, y, z, 1), cm |
| +0x10 | velocity (x, y, z), cm/s |

AI riders' records also have, at −0x56C, the scalar speed (cm/s), and flags at −0x530 (1 on the ground, 0 in the air) and −0x50C (0 ground, 1 air, 2 and 4 other states, 4 perhaps rails); the player's record doesn't.

**The save state** (fixed addresses, read once by `ssx3-probe trace` as it attaches and written to `<trace>.state.toml`, [traces.md](../traces.md) *The save state*; `crates/ssx3-probe/src/state.rs`): NewRace's working set-up `0x5355C8` (the event `+0x40`, kind, mode and event type `+0x48`–`+0x4A`) and the live one's event (`0x52FFB0` + 0x40); the stats `0x534F38` (profile 0's row of the player's character, 7 bytes); the rules' eight words `0x5302B8`–`0x5302D4`; the options word `0x535010`; the save banks at `0x4A66A8` (0x9B50 bytes each: profile 0, profile 1, the AI riders'; ten character records of 0xF88): every record's rivalries (`+0xBC1`, 30 bytes), and the player's character's whole record in profile 0 (flags `+0x278`, difficulties `+0x280`/`+0x284`, collectables `+0x004`). The character is the player rider's style bit (`+0x364`).

**Addresses move between sessions.** In one Snow Jam session the player's record sat at `0x146f630` (with a copy at `0x147c410`) and the AI riders' at `0x16e5ae0`, `0x18d1360`, `0x18e1e40`, `0x18f2920`, `0x1903400`; in another an AI record sat at `0x16e31c0`. To tell the player apart, steer while logging all candidates: only the player's turns (`reference/scripts/whoami.txt`).

## 4. Autopilot baseline

`ride-sim` on each course with the measured defaults: the autopilot starts in grid slot 0 and rides with the game's AI controller (`ai::Brain`) on its path, as the game's `--auto` does (`race::pilot_input`). A reset (a tool's aid, never in a player's game) puts the rider back on the line when stuck, lost (40 m from the race line **and** from the AI path it rides), falling (10 s of air) or making under 10 m of progress in 10 s.

| Location | Line to finish | Time | Mean speed | Resets | Rails caught |
|---|---|---|---|---|---|
| 6 | 3,141 m | 199 s | 23.1 m/s | 0 | 1 |
| 8 (Snow Jam) | 3,535 m | 195 s | 23.4 m/s | 0 | 1 |
| 11 | 2,463 m | 170 s | 19.5 m/s | 0 | 2 |
| 16 | 3,491 m | 185 s | 23.3 m/s | 0 | 0 |
| 24 | 3,381 m | 201 s | 22.3 m/s | 0 | 0 |
| 30 | 3,371 m | 204 s | 22.8 m/s | 0 | 2 |
| 32 | 3,858 m | 205 s | 21.5 m/s | 1 | 4 |
| 35 | 2,479 m | 154 s | 19.2 m/s | 0 | 3 |
| 42 | 3,002 m | 216 s | 19.6 m/s | 1 (no progress at 269 m) | 1 |
| 45 | 3,553 m | 184 s | 24.3 m/s | 1 | 2 |
| 48 | 2,034 m | 139 s | 20.2 m/s | 0 | 2 |

Measured 2026-10-17. Until then "lost" measured from the race line alone, which cuts corners the AI paths go round: on Snow Jam the paths ride a hairpin at 820–870 m (out to (−184,825, 48,978, −288,358) and back), which the game's AI riders ride to the centimetre at 2,594–2,647 cm/s in the reference traces, and the autopilot was put back 40 m away there although it was on the game's line; 29 resets on the eleven courses then (8: 1, 11: 5, 48: 7, …), 3 now.

**Snow Jam at 1,005–1,095 m, the kicker after the big drop** (2026-10-17, `ssx3-game --ride 8 --auto`): the autopilot flies the drop (3.2 s of air, 3,290 cm/s) and lands clean at (−197,992, 37,476, −294,653), crouches for the kicker's jump event, leaves a bump at 2,650 cm/s and crashes on that hop's touchdown 0.9 s later (crash 0x15F, ground tumble 0x16E, get-up 0x189 after 1.85 s), getting up at 530 cm/s at (−200,891, 35,151, −296,858). The AI's controller then holds the jump's crouch (no tuck) to the kicker's lip at (−202,600, 33,550, −296,450), up a rise it reaches at 260 cm/s: it rolls off the lip, crashes again (0x164), gets up in the hollow and crouches again, leaving at 73 s: about 12 s lost. The game's riders do the same there: in the traces, the AI riders that fly the drop crash on its landing (r4 in traces 5, 10, 13, 14, r3 in 12) with the same anims (0x15F, 0x16E, 0x189, 1.85 s), get up at 750–780 cm/s 15 m higher, crouch at once (state 2) and reach the lip at 1,450–1,680 cm/s; those that ride round land at 2,100–2,400 and crouch about 40 m before it. On the same slope the port's rider gains speed as theirs does (400–480 cm/s² at n.z 0.95, theirs 455), so the stall comes from where it got up, not from the physics; the game's AI has no reset for it either (`ai_wants_reset` counts only tumbling or 10 m off its path). `ride-sim --race --player` races with rider 0 on the autopilot as the game does and lists every rider's crashes, get-ups and resets.

Location 45 stalled from the grid start until rails came (2026-10-04): at 2,118 m the race line leaves the snow and follows the top rail of a bridge over a 30 m gap (`spline_ERA5_railmetal_3003`, which starts flush with the snow), so the AI is meant to grind across.

On Snow Jam the game's record is 2:57 (177 s); you took 3:06 with boost and tricks; the AI, slowed by a rider with no input, took 4:01–4:03. `ride-sim --race` (six riders, AI pacing against rider 0) has the winner at 2:57.35. Until 2026-10-04 the riders were put on the first surface below 10 m above their start slots, which on Snow Jam is the press tower's roof 10 m up, and dropped from it at the start; they now start on the snow at the slots (also under the start structures of locations 11, 35, 42 and 48). With the earlier guesses (1,400 gravity, 1.5e-4 drag, 1 cm stick) three courses stalled at gap jumps.

**Location 32 at 560–600 m** (2026-10-05; 23 resets for the autopilot, 21–60 for each AI rider in `--race`): the AI follows path 10, which runs level about 8.5 m above a dip, rises over a kicker and flies a gap about 15 m long (no ground within 40 m below the path at y −54,900 to −55,400) to land 5 m higher, at (78,697, −56,338, −61,664). The riders follow it horizontally (their "lateral" distance there is mostly height above the dip), cruise down at about 2,300 cm/s with no jump or speed event on the path, leave a lower lip 10 m early at about 1,900 cm/s and land 37 m below. Path 13 beside it is the event rail (`spline_DRA4_eventrail_1004`, rising 5 m, a speed event of 94 km/h before it); after a reset a rider reaches it at 833 cm/s and drops off it halfway. The geometric path choice (`ai_choose_path`) would pick path 10 in the game too, so either the game's riders are faster here or something bridges the dip that the port lacks (the `treetopatrig` there only shatters a treetop). Needs a PCSX2 comparison.

`cargo test` keeps every course finishing, 6 and 8 with at most 5 resets each (`crates/ssx3-race/tests/retail_courses.rs`, needs `SSX3_ISO`).

## 5. Tricks

**Controls**, from the game's control map (`DATA/CONFIG/INPUT.MAP`, `docs/code/tricks.md`): hold Cross to crouch and hold a D-pad direction with it to prepare a spin (left/right) or a flip (up front, down back); the shoulder buttons grab, each of the 15 combinations its own grab (L1 Method, L2 Mute, R1 Stalefish, R2 Indy, … all four Shifty); Square boosts on the ground and tweaks in the air (with the trick level up, the grab's Uber); the stick forward tucks, back brakes, and in the air adjusts the rotation (up to 100°). While cruising the D-pad also steers, tucks and brakes (whichever of it and the stick is pushed further); while crouching only the stick turns, and the D-pad prepares tricks. The port does the same.

**Scoring and the meter** are the game's (`docs/code/tricks.md`): a 180 is 500 points and a flip 1,800, a grab its table's points plus its rate while held, milestones for air time and long grabs, rails by length; the meter gains the points / 10,000, and the same trick landed again among the last ten scores and fills less.

**Spins, flips and grabs** are the game's too (`ssx3_rider::air`, `ssx3_rider::trick`): a spin turns by half turns at 4.5 rad/s (× 1.045 for the stat; up to 7.3 from a full prewind), a flip by whole turns at 3 rad/s, holding the D-pad on extends them, letting go finishes them at 5 to 7.5 rad/s; a grab's trick starts when its anim reaches the board (about 0.45 s), and the landing is a wipeout upside down or before a grab's anim is safe again (about 0.2 s after letting go). A landing turns the board by the spin; landing backwards rides switch. Still a guess in `TrickTuning`: 30% of the speed kept after a wipeout.

## 6. Rails

Rails are the grindable splines (`docs/formats/world.md` §6), 2,201 of the 2,659, told by name. The catch, the grind and leaving are the game's since 2026-10-04 (`docs/code/rails.md`): a capsule around the board reaches for the nearest rail, the rail step turns the velocity on to it, pulls along it by gravity and boost, and drifts the board across it unless the balance (the stick; the AI's tilt) holds it. A rail scores 50 points a metre when left. Location 45's race line follows a bridge's top rail (`spline_ERA5_railmetal_3003`), but the AI's path there leaves the snow some 26 m from the rail's start and drops into the gap, then resets past it; it did so before the rails were transcribed too. How the game's AI makes the bridge (its jump events there) is open. Nothing here is measured against PCSX2 yet.

## 7. Open

- Landings from more samples; the over-cap decay from cleaner runs; Square's effect (it raised speed 23.8 → 27.7 m/s once).
- How adrenaline fills (tricks) and drains with boost.
- Rider stats: read 2026-10-10 (below); everything measured above is at level 1 of 11 (a new career's 5 points, shown 1.0).

## 8. Rider stats

Seven per character and profile (5–55 points; `docs/code/backend.md`, *Characters and stats*), read by the board as level ÷ 11, the level the points ÷ 5 (integer): a new career 1/11, all 55 1.0; a computer slot (free ride's extra rider only) 0.5. An AI racer's are set for the race by the event's peak: level 1 on peak 1, 4 on peak 2, 7 on peak 3 (`ai_set_be_level`). Ported: `ssx3_rider::stats::Stats` on each `Board` (`stats`), yours from `--save`'s profile (else a new career's), the AI's by the course's peak. What each scales (all **code**):

| Stat (index) | Getter | Where | Effect |
|---|---|---|---|
| speed (0) | `0x1494C0` | `rider_speed_cap` | the cap's blend between the table's two ends (`surface::cap_target`, `cap_off_ground`); `ground_friction` reads it and discards it |
| acceleration (1) | `0x1493D8` | `ground_friction` | the low-speed friction × 1 / (1 + 0.31941402 × it); `ground_push` reads it and discards it |
| tricks (2) | `0x149690` | `rider_trick_anim_rate` | the grab anims' rate 1 + 0.29988 × it (`trick::grab_rate`; the AI's grab timing too); `rider_meter_add` reads it and discards it |
| edging (3) | `0x148D80`, `0x148E68` | `ground_friction`, `ride_ground_step` | the brake's friction × (1 + 0.46218693 × it); the edge angle's blend (it + 1); `ground_side_grip` reads it and discards it |
| spin (4) | `0x1495A8` | `state_air_enter`, `state_air_input`, `air_spin_times`, `air_flip_times` | the rotations' rates × (1 + 0.50025916 × it), against the press × 1 / (1 + 0.34949553 × it); the takeoff and spin anims' rates |
| toughness (5) | `0x148F50`, `0x149038` | `rider_mass`, `rider_contact` | the mass × (1 + 1.5003352 × it); the attacker's punch × (1 + 3.0001144 × it) |
| stability (6) | `0x149120`, `0x149208` | `air_touchdown`, `rail_step` | the pitch a landing allows × (1 + 0.299991 × it); the rail's push-out ÷ (1 + 1.6500762 × it) (`0x1492F0` has no caller) |

The average of the seven levels (`stats_average_level`) picks the points a landing needs for the player's cheer (`reaction::CHEER_POINTS`) and the sounds' rider class (`ssx3-audio`, not yet fed from the stats).
- The AI uses the same record layout and seems to obey the same caps; rubber-banding showed (the AI slowed to the player's pace).
- **Hops on rollovers.** On Snow Jam the port's autopilot leaves the ground about 85 times a race, 27 of them for under 0.15 s; the real AI rider (`session1.csv`, 600 s, its physics mode at record −0x50C) leaves about 52 times a race and almost never that briefly (2 in 600 s). Checked equal to the game: the ground step (`0x13D818`, the 40% cut of the speed into the ground, the leave rule at P[4] = 2.74 cm with `Rider+0x308` = 1 in every RAM snapshot), the probe (`0x13D1B8`), the fall-off's `rider_ollie(−1)` (a kick of 0.163 cm/s), the flight (`air_substep`), and the terrain (the game's cached 10 × 10 patch grids in `start.bin` match the port's to 0.05 cm). The takeoffs fall where the real AI's do, but there it stays up about 0.45 s while the port's board meets the slope again within five ticks. The likely difference: the touchdown (`air_contact`, `0x13A7B0`) runs its segment along the rider's up through the **posed board bone** (the bone palette's entry `Rider+0x8A0`), not the root, so a board raised by the air anim lands later and deeper; the landing then lifts the root to the spring's long length at most, which fits the real AI riding about 2 cm deeper into the port's terrain than the port's board does (median −2.0 cm against −0.6). The port lands at the root and puts the board on the surface. The size of it: in the fall clips (`basic.afl` 53–56, state 4's lean blends, faded in over 0.23 s) the board root bone sits 19–30 cm above the model's origin (× 0.85: 16–26 cm), against 2 cm in the riding clips (57, 58); so in a fall the root must sink well below the snow before the board bone meets it. **Ported** (`Board::posed.bone`, the touchdown through the posed `board_rootg`; the race picks and steps the anims with the physics, `ssx3_rider::anim`): on Snow Jam the autopilot now leaves the ground 76 times a race, 7 of them for under 0.15 s (was 27) and 41 under 0.5 s, with 1 reset (was 3); racing, 1–3 resets a rider. Still more than the game's; left to compare: the AI's ollies, the port's `AIR_CLIP_AFTER` (the air clip only after 0.15 s up, the port's own, so a short hop keeps the riding pose and its low board), and the details of the lean's shift of the root. **The start** (Snow Jam, coasting from the gate; the game's from `basics2.csv`, Zoe's record at `0x146f630`, as heights above the port's terrain): the ground is flat for about 25 cm past the gate, then 4.4°. The game's board sinks to about −0.7 cm on the flat, the spring throws it back up (vz +7 cm/s) as the crease comes, and it skims 0–5 cm over the snow from 0.13 s to 0.85 s, with one deep landing (the root to −12.6 cm, lifted to −1.6) once the fall state's clips hold the board up; coasting on, its root sits 2–4.7 cm under the snow. The port's board dips only −0.22 cm (its first contact takes the 40% cut; the game's log shows −21 cm/s, no cut, though its rows repeat and skip ticks), stays down until 0.37 s, then makes three short hops, each landing deep (−9 to −22 cm) because the fall clips are in by then; coasting on, its root sits about 0.5 cm under. So the game hops at the start too; the port's hops came later and landed deeper. **The ground itself was the difference:** the game's ground queries move each hit from the flat 9 × 9 triangles onto the curved Bézier patch (`0x32E468`; `docs/code/physics.md`), up to 3 cm away on curved snow, as much as the leave height; with the port's probe and touchdown doing the same, its heights match the RAM snapshots' stored ones within 0.03 cm (they were 0.7–3 cm off), the "deeper riding" was measured against the flat triangles, and the start skims as the game's does (up 4.9 cm, down, up 3.8, down, up 3.0). With that and the layer's crossfade done as the game's (below): on Snow Jam 69 takeoffs a race (the game about 52), 3 under 0.15 s (was 16; the game about 0.7); over the eleven courses 789 takeoffs (was 998), 73 under 0.15 s (was 195), 42 resets (was 57). Still open: its first contact after the push. The crossfade: the port kept only one previous clip, so a clip starting during a crossfade made the board bone jump (13.9 → 25 cm in a tick at the start); now each fades out on its own as the game's layer track does (`docs/code/anim.md`). The body's bump absorption (`+0x2C8`, −3 to +2.7 cm over a race) is ported; it eases to 0 in the air, so it hardly moves the touchdown (the eleven courses' numbers barely change). Step 13's easing of the board's up is ported (`Board::up`); only the drawn rider reads it, the forces using the ground's normal and the forward flattened into it, as the game's do. In the air the drawn rider follows the frame as the game's does (turned toward the predicted landing, held without one), no longer easing toward world up; the air step's normal is the frame too (step 3), with the ground queries taking outward normals and the body meeting the floor when a touchdown misses (`docs/code/physics.md`, In the port): over the eleven courses 693 takeoffs (was 796), 84 under 0.15 s (was 71), 32 resets (was 47), 1,938 s (was 2,047); on Snow Jam's race 6 resets in all (was 19).
