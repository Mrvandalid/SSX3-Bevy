# Board physics: tuning values

The board model is `ssx3_ride::board` (PLAN.md §4, Phase 4 step 1). Since 2026-10-04 its ground forces, turn, speed cap and flight are **transcribed from the game's code** (`docs/code/physics.md`), with the game's surface records and curves in `ssx3_ride::surface`; the measurements below are their check. The rest (following the ground, landing, walls, the ollie, the start, boost, rails) is still the port's own, in `board::Tuning`: measured on 2026-10-04 in the retail PAL game running in PCSX2 (§2) where it says so, guesses elsewhere.

Units: centimetres, seconds, cm/s. Timing is in seconds or 60 Hz logic ticks, never frames (§2: the game draws at 50 Hz but steps at 60).

## Contents
1. Values
2. How it was measured
3. The rider's state in RAM (PAL 1.0)
4. Autopilot baseline
5. Tricks (guesses)
6. Rails (guesses)
7. Open

## 1. Values

| Field | Default | Status | Evidence |
|---|---|---|---|
| `gravity_rise`, `gravity_fall` | 850, 1,900 cm/s² | **code** (`air_substep`: 14.1667 and 31.6667 cm/s per tick) | measured 14.2 and 31.7 cm/s per tick: 2,169 of 2,172 rising ticks and 8,205 of 8,208 falling ones in a race |
| `air_drag` | 0.2 /s | **code** (1/300 of the horizontal velocity per tick) | measured: the median ratio of horizontal speed over an air tick is 0.996667 in 5,742 air ticks of a race and 189 of the ollie runs, exactly 1 − 1/300 |
| ground forces | — | **code** (`ride_ground_step`) | gravity 1,300.85 cm/s² on snow, against the measured slope pull of 1,270 (a fit with drag 4.8e-5 × v²); the friction curve gives 260 cm/s² at 80 km/h against the fit's 240 |
| speed cap | 2,207 cm/s on snow | **code** (`rider_speed_cap`, every stat 1/11 in a race) | measured with no input: 22.07–22.18 m/s; after a drop the cap falls 3% of the gap a tick (1.8 /s), measured ~2.2 /s |
| `speed_cap` | 3,333.3 cm/s | **measured**, and the code's air cap | an AI rider spent 44 s of a 202 s race at exactly 3,333 cm/s (120 km/h); a falling player stops there too |
| brake | — | **code** (`ground_friction`: 4·w² × speed, w the smoothed brake) | measured: full brake 21.6 → 3 m/s in 1.1 s, 22.3 → 2.5 m/s in 1.5 s, hardest at first |
| turn | — | **code** (the heading turns toward the travel, offset by the lean; the edge and side grip turn the travel) | measured: full lock ~2.1 rad/s at 20–22 m/s with the board ~11° inside the travel; the transcription gives 2.08 rad/s and 11.5° (`board::tests`). A held full-lock carve cost 5–9 m/s² beyond the slope model; the transcription, 3–6 |
| `start_speed` | 585 cm/s | **measured** | speed in the first tick out of the gate (424 in another run) |
| `start_push_*` | 2.2 /s × (1,330 − v), for 2 s | **measured** (fit) | after the gate, ~16 m/s² extra on flat snow, fading by 13 m/s; a later slow-down to 7 m/s got no such push, so it belongs to the start |
| ollie | — | **code** (`rider_ollie`: kick = crouch² × (361.2 + 0.357 × speed, at most 708.4 from 35 km/h), within [361.2, 708.4] cm/s, along the normal tipped forward by 0.2; × 0.694–1 by the time since touching down) | measured from near the gate: taps held 3 and 15 ticks kicked +323 and +359 cm/s (the floor, 361, upward 354), a 1 s hold +572 and a 2 s one +601 (a full crouch at ~600 cm/s gives ~575) |
| `spin_rate` | 0 | **measured** | the stick in the air, also held from the crouch through the takeoff (a pre-wind), turned the rider record's travel direction under 2°/s: **spins don't turn the physics**. They turn the drawn rider, in `ssx3_ride::trick` |
| tuck | none | **measured**, and the code | holding the stick forward changed nothing measurable; in the code the crouch (`Rider+0x220`) rises only while an ollie charges, pushing 56.4 cm/s² and raising the cap to 84 km/h |
| boost | — | **code** (`rider_boost`: a strength of 1, 0.625 or 0.25 picked from the meter as the button goes down; it raises the speed cap 1–3 levels, to 99.45 km/h at full, and thrusts only when riding nearly straight, at most ~64 cm/s²; the meter drains 0.0015 a tick) | measured: boosting, the speed rose to 2,763–2,768 cm/s and held there, exactly the full boost's cap (2,763). An earlier reading of "+7 m/s² to 32.4 m/s" was taken on a steep stretch; let go, the excess decays as the cap falls (3% a tick, 1.8 /s; measured 2.1) |
| `stick` | 3 cm | guess | |
| landing | — | **code** (`air_touchdown`: the surface takes away its share of the speed into the ground, all of it on snow, 64% and 50% on powder with what's left capped at ~1,450–1,475 cm/s; none is given back) | measured: three clean landings seemed to keep 11–19% of the speed into the ground; read against the code, that was the spring settling |
| `land_min_nz`, `follow_cos`, `body_*`, `wall_bounce` | | guess | structural |

**What the model changed into:** SSX 3 is speed-capped arcade physics, not a drag equilibrium. Gravity is asymmetric in the air (floaty up, fast down). On the ground the pull down the slope (1,270) is weaker than falling gravity, drag is small, and the cap does most of the limiting. A flat-ground ollie at 600 cm/s rises 2.1 m and lands after 1.2 s.

## 2. How it was measured

- **Tools:** `ssx3-probe` (crate `crates/ssx3-probe`) talks to PCSX2 over PINE (`EnablePINE = true` in `PCSX2.ini`, slot 28011). `dump`, `find` (three dumps 0.5 s apart; positions that moved like a rider), `burst` + `correlate` (every float in RAM scored against the speed worked out from a position), `log` (polls ranges and writes a row whenever they change), `run` (plays a script of key presses timed by the game's tick counter and logs every tick).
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

**Addresses move between sessions.** In one Snow Jam session the player's record sat at `0x146f630` (with a copy at `0x147c410`) and the AI riders' at `0x16e5ae0`, `0x18d1360`, `0x18e1e40`, `0x18f2920`, `0x1903400`; in another an AI record sat at `0x16e31c0`. To tell the player apart, steer while logging all candidates: only the player's turns (`reference/scripts/whoami.txt`).

## 4. Autopilot baseline

`ride-sim` on each course with the measured defaults: the autopilot starts in grid slot 0, steers at a point ahead on the race line and never ollies or boosts. A reset puts the rider back on the line when stuck, lost (40 m off), falling (10 s of air) or making under 10 m of progress in 10 s.

| Location | Grid to finish | Time | Mean speed | Resets | Rails caught |
|---|---|---|---|---|---|
| 6 | 3,982 m | 164 s | 24.3 m/s | 0 | 2 |
| 8 (Snow Jam) | 4,248 m | 178 s | 23.5 m/s | 0 | 0 |
| 11 | 2,756 m | 135 s | 22.5 m/s | 4 | 5 |
| 16 | 4,056 m | 180 s | 22.5 m/s | 2 | 21 (a run of pipes) |
| 24 | 4,274 m | 204 s | 21.4 m/s | 4 | 4 |
| 30 | 4,375 m | 215 s | 21.0 m/s | 7 | 3 |
| 32 | 4,365 m | 244 s | 20.1 m/s | 10 | 2 |
| 35 | 2,701 m | 139 s | 20.2 m/s | 3 | 1 |
| 42 | 3,809 m | 190 s | 21.1 m/s | 6 | 1 |
| 45 | 4,212 m | 173 s | 23.6 m/s | 6 | 1 (the bridge) |
| 48 | 2,569 m | 126 s | 20.6 m/s | 4 | 1 |

Measured 2026-10-04 with rails. Location 45 stalled from the grid start until rails came: at 2,118 m the race line leaves the snow and follows the top rail of a bridge over a 30 m gap (`spline_ERA5_railmetal_3003`, which starts flush with the snow), so the AI is meant to grind across. Most resets elsewhere are where they were without rails; a catch changes everything after it, so the counts shift a little either way.

On Snow Jam the game's record is 2:57 (177 s); you took 3:06 with boost and tricks; the AI, slowed by a rider with no input, took 4:01–4:03. `ride-sim --race` (six riders, AI pacing against rider 0) has the winner at 2:57.35. Until 2026-10-04 the riders were put on the first surface below 10 m above their start slots, which on Snow Jam is the press tower's roof 10 m up, and dropped from it at the start; they now start on the snow at the slots (also under the start structures of locations 11, 35, 42 and 48). With the earlier guesses (1,400 gravity, 1.5e-4 drag, 1 cm stick) three courses stalled at gap jumps.

`cargo test` keeps every course finishing, 6 and 8 with at most 5 resets each (`crates/ssx3-ride/tests/retail_courses.rs`, needs `SSX3_ISO`).

## 5. Tricks (guesses)

**Controls**, from a player's description of the original (not measured): hold Cross to crouch and hold a D-pad direction with it (the D-pad is separate from the left stick, which steers, and does nothing but tricks) to prepare a spin (left/right), a flip (up front, down back) or both (diagonals); keep it held through the takeoff and in the air to keep turning. In the air L1, L2, R1 and R2 grab, alone or in combination, Circle tweaks a grab, and with a full meter a tweak is an Uber, which needs big air. Let go and the game turns the rider generously on to a safe landing. `ssx3_ride::trick` follows this: a prepared direction turns from takeoff, one picked up in the air only after `min_air`; releasing settles the spin to the nearest half-turn and the flip to the nearest whole turn at the turning rate; an Uber that hasn't finished by the landing is a wipeout. In ride mode Circle in the air tweaks rather than boosts (boost needs the ground; the physics already only boosts there).

`ssx3_ride::trick::TrickTuning`, none measured: a spin rate of 9.5 rad/s and a flip rate of 6.5 rad/s in the air (drawn only), tricks without a prepared direction starting after 0.4 s of air, a clean landing within 0.55 rad (31°) of a half-turn of spin and a whole flip, 100 points per half-turn, 250 per flip, 200 per second of grab plus 200 per second of tweak, 150 per extra grab combination in one jump, 1,000 for an Uber taking 1.2 s, 0.0015 of the meter per point, boost draining 0.4 of the meter per second, a wipeout keeping 30% of the speed. The AI grabs on any air past `min_air` (each rider on its own shoulder button) and scores rails, and its catch-up boost drains its meter like the player's: on Snow Jam an AI rider scores about 6,000 points a race, so its meter is mostly full, but boosting is limited to 2.5 s per full meter instead of unlimited while it trails. Grab names show as "Grab", "Tweaked Grab" or "Grab Combo": which button combination makes which named grab isn't mapped. In the original, a run of two ollies, a grab and a grab-spin, then 2 s of boost, left the meter at 17%, a score of 1,050 and a "Handplant" on a wall; the meter's address in RAM wasn't pinned down (it needs HUD readings at known ticks).

To measure next: the spin and flip rates (frames per 180 in a recording), how long a prepared direction must be held, how the score and meter grow with each part, the Uber's length and whether it spends the meter, the button combination behind each grab name.

## 6. Rails (guesses)

Rails are the grindable splines (`docs/formats/world.md` §6), 2,201 of the 2,659, told by name. A falling board catches one within `rail_catch` (60 cm) of its path if it came from above (no more than 15 cm below the rail) and travels along it (velocity within `rail_min_cos` = 0.35 of the rail's direction). A board on the ground catches a rail the same way where the rail is no more than 15 cm under the snow and within reach above it: rails that rise out of the snow are ridden on to, as the race line on location 45 does. Only the speed along the rail is kept (the game's `rider_catch_rail`), and a catch scores the jump's tricks like a landing. On the rail the motion is the game's (`rail_step`): gravity of 980 cm/s² along it, no friction, boost thrusting 2,450 cm/s² × its strength, and the speed cap off the ground (the fastest row, crouched: 95.45 km/h); a stall on an uphill rail slides back. Leaving at an end pops 277.8 cm/s along it. The game's grind balance and the board's tilt on the rail aren't modelled. The board leaves at an end, or with an ollie (crouch to charge, as on the ground), and can't catch the same rail for 0.4 s. A rail scores 150 points a second when left; a wipeout at the catch knocks the rider off. None of this is measured: how close a rail catches, the speed on it, whether the original catches a rail without a jump.

## 7. Open

- Landings from more samples; the over-cap decay from cleaner runs; Square's effect (it raised speed 23.8 → 27.7 m/s once).
- How adrenaline fills (tricks) and drains with boost.
- Rider stats (acceleration, edging, speed, spin, stability) presumably scale these values; all of the above is at 1.0.
- The AI uses the same record layout and seems to obey the same caps; rubber-banding showed (the AI slowed to the player's pace).
