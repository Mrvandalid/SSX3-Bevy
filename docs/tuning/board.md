# Board physics: tuning values

The board model is `ssx3_ride::board` (PLAN.md §4, Phase 4 step 1). It is rebuilt by observation, not from the game's code, so every constant sits in `board::Tuning`. Most defaults were **measured on 2026-10-04** in the retail PAL game running in PCSX2, by reading the rider's state from RAM every logic tick (§2). The rest are guesses and say so.

Units: centimetres, seconds, cm/s. Timing is in seconds or 60 Hz logic ticks, never frames (§2: the game draws at 50 Hz but steps at 60).

## Contents
1. Values
2. How it was measured
3. The rider's state in RAM (PAL 1.0)
4. Autopilot baseline
5. Open

## 1. Values

| Field | Default | Status | Evidence |
|---|---|---|---|
| `gravity_rise` | 852 cm/s² | **measured** | in the air, vertical speed drops 14.2 cm/s per tick while rising: 2,169 of 2,172 such ticks in a race had vz > 0 |
| `gravity_fall` | 1,902 cm/s² | **measured** | 31.7 cm/s per tick while falling: 8,205 of 8,208 such ticks had vz < 0 |
| `slope_pull`, `drag` | 1,270 cm/s², 4.8e-5 /cm | **measured** (fit) | from the start gate down Snow Jam's first slope, no input: acceleration = 1,270 × sin(slope) − 4.8e-5 × v² fits every 0.1 s sample from 14 to 22 m/s within ~0.25 m/s²; two runs came out identical (the game is deterministic) |
| `friction` | 0 | **measured** (fit) | the fit needs no constant term |
| `ground_speed_cap` | 2,210 cm/s | **measured** | with no input, speed sat at 22.07–22.18 m/s (≈ 80 km/h) while the slope steepened |
| `over_cap_rate` | 2.2 /s | **measured** (rough) | after a drop at 33.3 m/s, ground speed fell back to the cap with a time constant of ~0.46 s |
| `speed_cap` | 3,333.3 cm/s | **measured** | an AI rider spent 44 s of a 202 s race at exactly 3,333 cm/s (120 km/h); a falling player stops there too. Riders pass the ground cap by boosting or falling |
| `start_speed` | 585 cm/s | **measured** | speed in the first tick out of the gate (424 in another run) |
| `start_push_*` | 2.2 /s × (1,330 − v), for 2 s | **measured** (fit) | after the gate, ~16 m/s² extra on flat snow, fading by 13 m/s; a later slow-down to 7 m/s got no such push, so it belongs to the start |
| `brake` | 1,400 cm/s² | **measured** (rough) | full brake: 21.6 → 3 m/s in 1.1 s, and 22.3 → 2.5 m/s in 1.5 s, hardest at first |
| `turn_rate_*` | 3.1 → 2.1 rad/s by 20 m/s | **measured** | full lock on snow: ~2.1 rad/s (90–170°/s) at 20–22 m/s, 2.3 at 12 m/s, 2.7 at 8 m/s |
| `jump_speed_charged`, `charge_time` | 600 cm/s, 1 s | **measured** | the kick along the board's up vector: +572 cm/s after a 1 s hold, +601 after 2 s, in your race +520 to +650 |
| `jump_speed` | 450 cm/s | guess | the tap and the half-second hold landed while the rider was in the air or crawling; not measured yet |
| `spin_rate` | 0 | **measured** | full stick for a second in the air turned the board less than 2°: the stick alone doesn't spin; spins come with tricks (Phase 4 step 3) |
| tuck (`tuck_drag`, `tuck_push`) | none | **measured** | holding the stick forward changed nothing measurable; the original has no tuck |
| `grip`, `carve_keep` | 6 /s, 0.85 | guess | short full-lock turns at 20–22 m/s kept the speed; long ones lost a lot, but on terrain that also climbed |
| `stick` | 3 cm | guess | |
| `land_keep` | 0.5 | guess | |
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

`ride-sim` on each course with the measured defaults: the autopilot steers at a point ahead on the race line and never ollies or boosts. A reset puts the rider back on the line when stuck, lost (40 m off), falling (10 s of air) or making under 10 m of progress in 10 s. Times run from the lead-in's start, ~530 m before the gate on course 8.

| Location | Line to finish | Time | Mean speed | Resets |
|---|---|---|---|---|
| 6 | 3,982 m | 164 s | 24.2 m/s | 1 |
| 8 | 4,790 m | 211 s | 22.6 m/s | 1 |
| 11 | 3,161 m | 164 s | 20.8 m/s | 8 |
| 16 | 4,521 m | 211 s | 21.5 m/s | 4 |
| 24 | 4,764 m | 223 s | 21.7 m/s | 3 |
| 30 | 4,375 m | 228 s | 20.0 m/s | 4 |
| 32 | 5,070 m | 298 s | 20.2 m/s | 13 |
| 35 | 3,100 m | 148 s | 21.6 m/s | 1 |
| 42 | 3,809 m | 183 s | 21.8 m/s | 8 |
| 45 | 4,839 m | 202 s | 23.0 m/s | 5 |
| 48 | 3,181 m | 148 s | 22.7 m/s | 2 |

All 11 finish. With the earlier guesses (1,400 gravity, 1.5e-4 drag, 1 cm stick) three courses stalled at gap jumps. For comparison on course 8 from the gate: the game's record is 2:57, you took 3:06, and the AI, slowed by a rider with no input, took 4:01–4:03.

`cargo test` keeps locations 6 and 8 finishing with at most 5 resets each (`crates/ssx3-ride/tests/retail_courses.rs`, needs `SSX3_ISO`).

## 5. Open

- The tap ollie, landing losses, carving losses in long turns, and the over-cap decay need cleaner runs.
- Boost: how much it adds, and how adrenaline fills.
- Rider stats (acceleration, edging, speed, spin, stability) presumably scale these values; all of the above is at 1.0.
- The AI uses the same record layout and seems to obey the same caps; rubber-banding showed (the AI slowed to the player's pace).
