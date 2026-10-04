# Board physics: tuning values

The board model is `ssx3_ride::board` (PLAN.md §4, Phase 4 step 1). It is rebuilt by observation, not from the game's code, so every constant sits in `board::Tuning`. **None is measured yet.** The defaults are first guesses: some from physics, some picked so the autopilot gets down the real courses at believable speeds. This file records each value, where it came from, and how to measure it.

Units: centimetres, seconds, cm/s. Timing is in seconds, never frames: the PAL game may run at 50 Hz (PLAN.md §2).

## Contents
1. Values
2. How to measure
3. Autopilot baseline

## 1. Values

| Field | Default | Basis | Measure by |
|---|---|---|---|
| `gravity` | 1400 cm/s² | guess: 1.43 g, floatier games often use more than real | air time and apex of a standing ollie: `h = v²/2g`, `T = 2v/g` |
| `friction` | 0.04 | waxed board on snow | coast to a stop on a flat; deceleration at low speed |
| `drag` | 1.5e-4 /cm | raised from 9e-5 so top speeds sit near 40–45 m/s instead of 53 | terminal speed on a long, even slope: `drag = (g sinθ − μ g cosθ) / v²` |
| `tuck_drag` | 0.7 | guess | the same terminal speed, tucked |
| `tuck_push`, `tuck_push_speed` | 300 cm/s², 600 cm/s | guess, so a rider at rest on a flat can move off | acceleration from rest on a flat while holding forward |
| `brake` | 900 cm/s² | guess | stopping distance from a known speed |
| `turn_rate_slow`, `turn_rate_fast`, `turn_fade_speed` | 2.2, 1.1 rad/s; 2500 cm/s | guess | heading change per second at full lock, at a few speeds |
| `grip` | 6 /s | guess | how fast the travel direction follows the board after a sharp turn |
| `carve_keep` | 0.85 | guess | speed lost through a held full-lock turn |
| `jump_speed`, `jump_speed_charged` | 420, 650 cm/s | ollies of 0.6 m and 1.5 m at this gravity | apex of an ollie, tapped and fully charged |
| `charge_time` | 0.6 s | guess | hold time after which a longer hold stops adding height |
| `spin_rate` | 9 rad/s | guess: a 360 in 0.7 s | spin count against air time |
| `stick` | 3 cm | raised from 1 cm: at 40 m/s the board hopped for one or two frames on every small bump | how often the original leaves the ground over rollers at speed |
| `follow_cos` | 0.82 (35° per step) | guess | (structural, not a feel value) |
| `land_min_nz` | 0.35 (70° slope) | guess | the steepest face that can be landed on |
| `land_keep` | 0.5 | added so a steep landing doesn't halve the speed; plain physics is 0 | speed just before and just after a landing on a downslope |
| `body_radius`, `body_height` | 35 cm, 90 cm | a rider's torso | (geometry) |
| `wall_bounce` | 0.1 | guess | speed after a head-on hit on a rock wall |

## 2. How to measure

PLAN.md §4: find the player struct in RAM, log speed, height and boost per frame for a reference run, log the same from the port, and compare the curves.

- **The port's side exists:** `ride-sim <bam.ssb> <location> --csv out.csv` (autopilot) and `ssx3-game --ride <location> --ride-log out.csv` (player or `--auto`) both write one row per step: `t,s,x,y,z,vx,vy,vz,speed,grounded,air,nz,surface,steer,tuck,wall` (`ssx3_ride::sim::Sample::csv`).
- **Finding the player in RAM:** the race lines give the start of every course in game coordinates (`ride-sim` prints the location's line; the first point is the start). The player's position should be a float triplet within a few metres of it at the start of a race, in the same units (cm, Z up). Search EE RAM for floats near those values, then watch which candidate moves as the rider does. Velocity is likely nearby in the same struct.
- **Human step:** reading RAM needs PCSX2's PINE interface (`EnablePINE = true` in `PCSX2.ini`, slot 28011) or savestates taken mid-race (a `.p2s` is a zip whose `eeMemory.bin` is the 32 MB EE RAM, searchable offline). Neither exists yet.
- **Without RAM:** frame-stepped video still gives air times (count frames, divide by 50 or 60 Hz) and spin rates.

## 3. Autopilot baseline

`ride-sim` on each course with the defaults above, 2026-10-04: the autopilot steers at a point ahead on the race line and tucks when pointing the right way; it never ollies. A reset puts the rider back on the line when stuck, lost (40 m off), falling (10 s of air) or making under 10 m of progress in 10 s.

| Location | Line to finish | Result | Time | Mean speed | Resets |
|---|---|---|---|---|---|
| 6 | 3,982 m | finished | 136 s | 30.6 m/s | 1 |
| 8 | 4,790 m | finished | 177 s | 27.7 m/s | 2 |
| 11 | 3,161 m | finished | 152 s | 21.9 m/s | 6 |
| 16 | 4,521 m | finished | 195 s | 25.1 m/s | 9 |
| 24 | 4,764 m | stopped at 2,416 m | 400 s | 14.8 m/s | 149 |
| 30 | 4,375 m | finished | 200 s | 23.4 m/s | 6 |
| 32 | 5,070 m | stopped at 1,945 m | 400 s | 19.6 m/s | 56 |
| 35 | 3,100 m | stopped at 2,461 m | 400 s | 20.9 m/s | 52 |
| 42 | 3,809 m | finished | 171 s | 24.0 m/s | 8 |
| 45 | 4,839 m | finished | 242 s | 22.5 m/s | 11 |
| 48 | 3,181 m | finished | 155 s | 22.6 m/s | 4 |

What stops the three: **gap jumps.** In location 24 at 2,410 m the line climbs 16 m off a kicker and lands 30 m on, over a 70–78 m drop; location 32 has one at 1,290 m. The autopilot arrives too slow (in 24, straight out of a 2.6 s jump that lands on the kicker), drops into the gap, and every reset puts it back before the gap at 15 m/s. The race line arcs over these gaps, so the AI-path points may encode the game's own jump trajectories: their curvature over a gap gives `g / v²` for the speed the line was made at, a second way at gravity once speeds are known.

Before trigger volumes were excluded from collision (`collide::hull_role`), location 8 took 260 s with 17 resets, nearly all against `Load`/`Unload`, `RaceRideState`, `startmode` and `bcvolume` hulls lying across the race line.

`cargo test` keeps locations 6 and 8 finishing with at most 5 resets each (`crates/ssx3-ride/tests/retail_courses.rs`, needs `SSX3_ISO`).
