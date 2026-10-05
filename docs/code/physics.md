# The board physics

The rider's movement, read from the code. See `docs/tuning/board.md` for the measured values these should reproduce, and [rider.md](rider.md) for the rider object's fields.

## Structure

The rider's state machine (`Rider+0x77C`, built by `rider_machine_construct`, which starts it in mode 6, state 0xE) has two switches: the **state** at `+0xDE4` (riding, crouching, air…, [rider.md](rider.md)) and the **physics mode** at `+0xDE0`, set through `rider_set_physics_mode` (leave the old mode, store, enter the new). `rider_physics_step` (`0x111408`) runs the mode's step:

| Mode | Step | Object | Seen in |
|---|---|---|---|
| 0 | `ride_ground_step` `0x13D818` | the machine itself | riding, crouching |
| 1 | `ride_air_step` `0x139A20` | machine + 0x20 | in the air, just after landing |
| 2 | `phys_tumble` `0x136E98` | machine + 0x30 | crashed: the tumble ([crash.md](crash.md)) |
| 3 | `0x136958` | machine + 0xA0 | frozen: only `rider_sync_frame` (waiting at the gate, respawning) |
| 4 | `rail_step` `0x13AF28` | machine + 0xB0 | grinding |
| 5 | `0x1391A8` | machine + 0x110 | the timed arc of `rider_jump_to_target` (not read) |

The ground step's object is the machine: `+0x00` the wobble phase, `+0x04` and `+0x08` the spring's two lengths, `+0x0C` a flag set when the board leaves the ground, `+0x18` the rider.

## Data

- **Surface records**: 0xB0 bytes (44 floats) each, one per surface type `Rider+0x438` (the ground probe takes it from the material under the board), at `[[[gp−0x848] + 0x84] + 0x44]`. Floats by index, surface 0's value in brackets: 0 gravity along −Z [1300.85]; 2 the side grip [3.50]; 3 the edge angle at full lean, degrees [45]; 4 the height above the ground beyond which the board leaves it [2.74]; 5, 6 the spring's lengths, × the model scale [0.5, 2.50: 0.425 and 2.13 cm at 0.85]; 7 the spring's damping [5.01]; 8 the speed the push aims for, km/h [51]; 9 the push's gain [2.0]; 10, 11 grip terms [1.1, 0.1]; 12 a turn term [1]; 13 the grip's growth with speed [27]; 14 the rate at which the board turns its up vector to the ground, /s [20]; 36–43 the forward friction curve, four (km/h, coefficient /s) points [0 → 0, 30 → 0.05, 80 → 0.117, 120 → 0.133]. Surfaces 0–3 in RAM differ in gravity (1300.85, 1300.85, 1151.31, 999.14), side grip, push and friction; 2 and 3 are powder (the rider leans back on them, and the friction depends on how deep the board sinks).
- **Speed curves**: piecewise-linear, four (km/h, value) points, speed in cm/s × 0.036. Pointers at gp−0x1FC8 … gp−0x1F98; in RAM:

| Pointer | Points (km/h → value) | Use |
|---|---|---|
| gp−0x1FC8 | 0 → 0.2, 40.5 → 0.81, 50.9 → 0.36, 120 → 0.25 | lean a's target in powder (surfaces 2, 3) |
| gp−0x1FC0 | 0 → 41.0, 20.8 → 10, 50.1 → 10, 120 → 10 | the turn: degrees of heading per unit of lean |
| gp−0x1FB8 | 0 → 1.06, 20.7 → 1.10, 68 → 1.02, 120 → 1 | the turn: a gain |
| gp−0x1FB0 | 0 → 1.75, 49.4 → 1.73, 80 → 1.75, 120 → 0.89 | the side grip, by the forward speed |
| gp−0x1FA8 | 0 → 0.80, 40.1 → 0.76, 90.9 → 0.77, 120 → 0.70 | the edge angle: low end |
| gp−0x1FA0 | 0 → 0.95, 45.6 → 0.95, 100.2 → 0.95, 120 → 0.90 | the edge angle: high end |
| gp−0x1F98 | all 0 | an extra turn by lean when moving along the board (so: none) |

- **Rider stats** (`0x1494C0` speed, `0x1493D8` friction, `0x148E68` and `0x148D80` edging, …): stat k = level / maximum. The level is `Rider+0xB34` when positive, else a default from the table at `0x534F38` (3 rows of 0x46 bytes by a character flag, 7 bytes per class, divided by 5); the maximum is the byte at `0x5302E0` + class·15 + k. The class and flag come from a record (0x1C bytes at `0x535528`) picked by `0x52FFB0[character]`. In RAM every default is 5 (level 1) and every maximum 11, so **in a race every stat is 1/11** for every rider. `0x1477E8` returns 0.5 for all stats in some mode (not read).
- **Speed cap** (`rider_speed_cap`, `0x11B3F8`), into `+0x2E4` each step. From a table at `0x4A5D10`, km/h: two outputs (stat 0 and stat 1, blended by the speed stat), each with rows by surface (row 0 powder, 1 snow, 2 faster; surface record float 1 is −1 on powder, 0 on snow) and per boost level 0–3 a pair (upright, crouched), blended by the crouch `+0x220`:

| Boost level (boost `+0x2FC`) | Snow, stat 0 | Snow, stat 1 | Powder, stat 0 | Powder, stat 1 |
|---|---|---|---|---|
| 0 (< 0.1) | 79 / 84 | 84 / 89 | 70 / 75 | 75 / 80 |
| 1 (< 0.4) | 84 / 89 | 89 / 94 | 75 / 80 | 80 / 85 |
| 2 (< 0.8) | 89 / 94 | 94 / 99 | 80 / 85 | 85 / 90 |
| 3 | 99 / 104 | 104 / 109 | 90 / 95 | 95 / 100 |

  In a race (stat 1/11), upright on snow without boost: 79.45 km/h = 2,207 cm/s, as measured (22.07–22.18 m/s). Riding switch without boost: × 0.98. The cap moves toward its target by 10% of the gap per step when rising, 3% when falling. In the air it is 3,333.33. With `+0x2F4` > 10 and boost, at least `+0x30C`.
- **Rider fields** the step uses (beyond [rider.md](rider.md)): `+0x2E4` the speed cap (above; 2,220.3 cm/s riding, 2,314.1 crouching, 3,333.3 in the air in the snapshots); `+0x2FC` the **boost** (0–1); `+0x300` the time scale (1.0: the step's dt is +0x300 / 60); `+0x308` a flag (0 lets the step snap the board to the ground); `+0x370` the ground normal (vec4; `+0x378` its Z); `+0x3A0`, `+0x3B0` the board's forward and side directions in the ground plane; `+0x3D0` the ground's own velocity; `+0x3F8` the forward friction just applied; `+0x454` the board's height above the ground (negative: pressed in); `+0x758` how far the spring is compressed (0–1); `+0x2DC` a ground spin in progress (an angle).

## `ride_ground_step` (`0x13D818`)

One 60 Hz step on the ground, in order:

1. `rider_wind` (`0x125970`): when `+0x874` is set, a course wind pushes the rider along a direction from a 512-entry sine table (skimmed). The velocity `+0x1E0` is cut to the speed cap `+0x2E4`. dt = `+0x300` / 60. P = the surface record. s = the model scale.
2. The spring lengths approach s·P[5] and s·P[6] by at most 100·dt per step.
3. The velocity relative to the ground, `rel = +0x1E0 − +0x3D0`, split along the normal (vn), the board's forward (vf) and side (vs). L = −lean (`+0x1F0`).
4. Forces (accelerations, cm/s²):
   - Normal: the spring `0x13C878(h = +0x454, vn)`. Above the ground (h > 0): P[0]·h·(−1/30), less P[7]·vn if vn > 0. Pressed in by less than the first length: −P[0]·h / length₁ − P[7]·vn. Deeper: P[0]·(1 − 2(h + length₁)/(length₂ − length₁)), h held at −length₂, less P[7]·vn. It also sets `+0x758` = max(0, −h / length₂). Dropped if negative while the normal points down.
   - Forward push (`ground_push`, `0x13C948`): the boost's thrust, none while braking or when `+0x470` ≥ 0. A heading factor f is 1 with surface flag 0x10 (`+0x2D4`), else 1 − |heading − `+0x4CC`| / 90° (a direction to push toward, within 90°). The thrust input p = 0.17·boost, at least 5.5·f while `+0x2E8` > 0 (a time added by the virtual method `0x10E770`, whose callers aren't found; it also stops the boost draining the meter). With p > 0 and |lean| < 0.08: push = p·(0.08 − |lean|)·(2350 + 1052.77·max(0, forward.z)). Then below the surface's push speed (P[8] km/h, × 0.5 when `+0x434` > 16) the gap to it (at most 1111 cm/s; × |n.z| on surfaces 11–13) adds **max**(f, 0.2 in anim 0x16, else 0) × gap: riding along the race line below 51 km/h, the board is pushed toward it at P[9] × gap (2 /s on snow), which is what the measured "start push" (2.2 /s × (1,330 − v)) was; braking stops it. Total: P[9] × push (× 0.5 when `+0x434` > 16) + 56.4 × crouch; zero with f ≤ 0 when `+0x434` > 16. (`+0x434` is 0 in a race. The two maxima are the EE's `max.s`, COP1 funct 0x28, which an earlier reading took for a minimum.)
   - Forward friction (`ground_friction`, `0x13CCF0`), stored at `+0x3F8`: −vf × (C(|vf|) × (k(1 − m) + m) + 4.0·w²·(1 + 0.036·stat)) × up × stance − 0.3·w·slope, where C is the surface's friction curve, m = min(1, |vf| / 1666.7), k = 1 / (1 + 0.32·stat), w = |`+0x214`|, the brake, slope = 0 on ground steeper than 84° (n.z < 0.1), rising to 1 at n.z = 0.2; up = 0.6 while moving upward; stance = 1.115 when `+0x320` ≠ `+0x324` (riding switch, [tricks.md](tricks.md)) without `+0x2FC`. Powder multiplies by 0.5 − h / length₂. At 80 km/h on snow it's about 260 cm/s², against the measured fit's 240.
   - Side grip (`ground_side_grip`, `0x13D028`): only when the lean is against the side slip: −P[2] × S(|vf|) × |L| × vs, divided by (1 + 4·`+0x2FC`), S the side-grip curve.
   - **Edge:** the angle θ = P[3] × (a + (c + 1)(b − a)) degrees × L, with a, b the edge curves at the speed and c a rider stat (`0x148E68` on the character `+0x86C` and `+0xB34`). The normal force k = min(normal, 2·P[0]) / cos θ pushes along the normal tilted by θ toward the side: n·(normal − k) + (n cos θ + side sin θ)·k.
   - Gravity (0, 0, −P[0]).
   - With `+0x308` zero, a further −1000 along the normal.
5. If the board is more than 10 cm into the ground (h + length₂ < 0, held at −10): it's pushed out along the normal, and the velocity and acceleration lose their components into the ground. With `+0x308` zero and h ≥ 0, the board is snapped down to the ground (h = 0).
6. Braking (|`+0x214`| > 0.5) below 500 cm/s on ground flatter than 30° (n.z > 0.8661): the relative velocity is kept at 0.9 a step (zero below 1.4 cm/s), the acceleration dropped: the rider stops.
7. **Integration:** position += velocity·dt, then velocity += acceleration·dt.
8. The body's bump absorption: the target of `+0x2C8` (root shift along Z) is (`+0x2C8` + 10 × the drop along the board normal this step) × (1 − 20·dt), within [−20(1 − crouch), 10·crouch], × s; zero in landings (category 10), categories 4 and 5, and anim 0x16. Its rate is 100·dt.
9. **The turn** (skipped while charging an ollie, state 2, on ground steeper than 49°, n.z ≤ 0.65; and when not moving): slip = asin of the angle from the velocity to the board's forward, about the normal. The heading should move by −slip + ((P[12]·(1 − L²)·0.4 + 1.1) × L × T(speed) degrees) / (0.995568·crouch + 1) × G(speed), negated when riding backwards (T, G the turn curves). That is: the board turns to line up with its velocity, offset by the lean, less when crouched. It turns by that times a grip: min(1, P[13]·speed²·10⁻⁶·dt), scaled by q = min(1, P[11] + max(0, min(1, speed / 555.6) × (0.5 − |rel·e| / speed) × 2·P[10])), where e is across the fall line, but by at least 0.9·|L| when the lean turns the same way. No grip during a ground spin (`+0x2DC`). The turn is held within ±2π·dt (one turn per second) and the rider rotated about the normal by it (`0x11DFE0`).
10. **A ground spin** (`+0x2DC` ≠ 0, left by the air state's exit: the spin rate × 0.75 rounded up to π/2, 3π/2 or 5π/2 rad/s, signed by the way the spin was turning, [tricks.md](tricks.md)): θ is the angle of the velocity in the ground plane from the board's forward toward its left side (from its tail with `+0x320` set). What's left to turn: wrap(π − θ) when θ and the spin have the same sign (to the tail's line-up), else −θ (back to the nose's); while |spin| > π, half a turn more (+π the way of what's left), the spin easing toward 0 by 8.203 rad/s². Within 15° (0.2618) the spin is cleared; otherwise the turn is −dt × clamp(left × 8.203 / (π/4), ±8.203), combined with step 9's (the larger of two the same way, else their sum). Then a turn of −max(0, v̂·forward − 0.1) × the lean × a speed curve (`gp−0x1F98`), which is zero throughout in this build.
11. The ground probe (`ground_probe`, `0x13D1B8`): it casts a segment of radius 0.5 along the old normal, from 100 below to 200 above the probe point: the root moved sideways by the lean, as in `rider_lean` (side × 45 × scale × lean). Among the hits it prefers those whose normal is within 73° of the old one (·n ≥ 0.3), then the one nearest 50 above the probe point, then the object priority. It sets the normal (`+0x370`, the previous one kept at `+0x380`), the hit point (`+0x460`), the ground's velocity (`+0x3D0`), the surface type (`+0x438`, from the material; −1 → 0), the surface flags (`+0x2D4`), the object (`+0x430`), the height `+0x454` = (probe point − hit)·n, and the board's forward and side in the ground plane (`+0x3A0`, `+0x3B0`). It returns the lateral distance from the probe point to the hit. With no hit: normal +Z, no ground velocity, surface 0. The segment query (`world_segment_hits`, `0x3339C0`) tests each terrain patch whose box it crosses as a grid of 9 × 9 quads (`patch_segment_hit`, `0x32B1A8`: 10 × 10 points cached per patch by `patch_grid_cached`, `0x327498`; each quad split along the diagonal from (i + 1, j) to (i, j + 1); flat face normals; the hit's uv the cell centre, (i + 0.5) / 9, refined by the patch's callback; a coarse 3 × 3 query exists for other callers), then the collision hulls. Back in the step (`0x13EBF4`), off surfaces 2, 3 (powder) and 13, the velocity relative to the ground's loses 40% of its component along the normal, both ways (the change's Z held at −40 cm/s or more), and is rescaled to its old speed: what the spring's bounce puts across the ground turns along it. The board doesn't sit still on the spring: the RAM snapshots show h between −1.8 and +0.6 cm on snow.
12. **Leaving the ground:** no contact, or higher than P[4] above it: the flag at `+0x0C` is set (with `+0x308` set, or when the probe found nothing and `+0x308` is zero), and the step ends.
13. In contact (hit distance under 5): the board's up vector (`+0x1C0`) turns toward the normal, tipped up by half its Z, by asin(|axis|)·P[14]/60 per step.
14. Lean a (`+0x208`, the rider's pitch): on surfaces 2 and 3 its target is the powder curve at the speed (the rider leans back), rate 3·dt·|gap|; elsewhere 0 at 3·dt.
15. The board's ground-alignment weight (`+0x2BC`) aims at 1 while riding, 0 in powder, landings (category 10), category 5, anims 0x16 and 2; rate 3·dt.
16. **Wobble:** w = min(speed·0.00036, 1) × (|L| + |brake| + 0.1); the phase advances by 2.65·w per step (wrapping at 2π) and the board's raise `+0x31C` = 7.5·w·sin(phase).
17. `rider_sync_frame` (`0x11E098`): normalises the root rotation `+0x120` and writes the physics frame from it: position `+0x1D0` = `+0x110`, and the rotation's X, Y, Z axes to side `+0x1A0`, forward `+0x1B0`, up `+0x1C0`.

**Checks against measurement:** the speed caps (2,220 vs the measured 2,210 cm/s, 3,333 in the air) and gravity on snow (1,300.85 vs the measured slope pull of 1,270 cm/s²) agree.

## `ride_air_step` (`0x139A20`)

1. `rider_wind`.
2. The flight (`air_predictor_step`, `0x113648`, on the AirPredictor at `Rider+0x788`): it integrates in fixed steps of 1/60 s (`air_substep`, `0x1139A0`) and interpolates the position and velocity within a step. Each substep: position += velocity / 60; velocity += (−vx/300, −vy/300, −14.1667 while rising or −31.6667 while falling, per step), cut to 3,333.33 cm/s. That is gravity 850 cm/s² rising and 1,900 falling (measured: 852 and 1,902) and a horizontal drag of 0.2 /s. It also searches ahead for the landing (`0x113200`, restarted by `0x113618`): predictor `+0xAC` status (1 found, 3 none), `+0x98` the predicted landing time, `+0xA0` the time now, `+0x90` the surface there, `+0x94` its flags, `+0x10` and `+0x20` a direction and the normal there. Past 60 s of flight the prediction gives up.
3. The normal is set to the rider's up (`+0x180`), the ground velocity to zero.
4. **Turning toward the landing** (when a landing is predicted on a surface whose record float 17 is zero and whose flags have bit 3): over the time left (dt / (landing time − now)), the rider turns toward the landing normal (`air_orient`, `0x121AA0`): the shortest rotation that brings its up onto the normal, then, given a direction, a turn about it that brings its forward onto the direction (sign matched to the forward), turned at the rate that arrives at the landing (the angle / the time left), at most 6.63 rad/s (its arguments: a fraction f and a cap c per tick; it turns by min(c, f × the angle) / 60). In state 5 (air) while spinning faster than 5° (`machine+0x258`), only the up is turned.
5. `rider_sync_frame`.

## In the port

`ssx3_ride::board` transcribes the ground step (steps 1–12: the spring and its lengths, the forces and turn, the push out, the probe and the leave rule, `Board::probe`) and the flight, colliding with patches as the game's 9 × 9 grid (`collide::PATCH_CELLS`), with these departures: the probe is a ray, not a segment of radius 0.5, and ties go to the nearer hit rather than the object priority; the ground's own velocity is zero; the push's heading factor is taken from the rider's path (`+0x4CC`: an AI rider's own path, the player's the race line), and `+0x2E8` is never set; the boost is the game's (strength from the meter, cap levels, thrust; the meter fills from the tricks, [tricks.md](tricks.md)); landing takes away the speed into the ground as the game does (the port's own probe finds the ground); on a rail the speed along it follows the game's rail step, the catch and the rail's geometry being the port's own; the ollie is the game's (`rider_ollie`) except on very steep upslopes and off walls. The crouch rises only while an ollie charges, as in the game's crouch state. In the air the board predicts its landing at the takeoff by stepping the flight until it meets the world (`Board::predict`: the time, the normal, the velocity there as the direction, the surface; for the anims, the AI, the wall turn), where the game's predictor searches again as the flight goes on; the board turns toward it as step 4 does (`Board::orient_to_landing`; the surface flag bit 3 is taken as set, as on the snow's 0x49). The ground spin after a landing is the game's (`Board::spin_on`). Riding switch is the game's ([tricks.md](tricks.md)): riding backwards faster than 4 km/h without braking turns the board's frame round (`Board::switch_stance`), and switch without boost the friction is × 1.115 and the cap × 0.98.

## The start gate (state 6)

`state_gate_enter` (`0x12BE20`) takes the stance into the frame, plays anim 0, or anim 1 after a reset (state `+0x00` = 2), and clears the state's fields; `state_gate` (`0x12BF68`) turns the boost off and runs the sub-state:

- **0, waiting** (`gate_wait`, `0x12C230`): the rock `+0x10` aims at 0.62 with the stick forward (the pad's 6-bit vertical field / 31), 0.31 at rest and 0 back, at max(0.9, 4.5 × the gap) a second; `+0x04` counts the time since it last moved, `+0x0C` and `+0x08` keep where it last rose and fell. Anim 0 (clip 32, update kind 8, `anim_kind_gate_rock`, `0x1045D8`) holds its clip at the rock × its length: the rider leans on the gate's bar. When the race is in its running state (`race_go`, `0x12C028`, and `0x12C078`): with the stick forward and the rock moving within 0.4 s, a push of (rise − fall) × 2027.8 × (1 − rock) / (time + 1), but at least 555.6 cm/s, which the formula can't reach (its most is 507): every rider pushes off at 555.6 cm/s. Sub-state 1.
- **1, pushing off** (`gate_push_off`, `0x12C408`): the rock rises to 1 by 0.015 a tick, the crouch aims at 1; still frozen (physics mode 3) with the rock at 0.62 or more, the velocity becomes the forward × the push and physics mode 0 rides; at 1, anim 6 (the five-clip lean blend on clips 40–44) and the riding state (or the fall in the air). At rest that's 21 ticks at the gate and 26 more crouched.
- **2, placed by `rider_respawn_at`** (`0x1234D0`, a rider vtable method; resets go through state 9 instead, [rider.md](rider.md)) (`gate_respawn_wait`, `0x12C0C0`): anim 1 (clip 33, looping) until the stick goes forward, then anim 2 (clip 34, 53 frames) and sub-state 3.
- **3** (`gate_respawn_push`, `0x12C130`): the crouch aims at 1; past the middle of anim 2 while frozen, the velocity becomes the forward × 555.6 and physics mode 0; when anim 2 has gone (its end crossfades to riding), the riding state.

The port (`board::Gate`): the race rocks the riders at the gate during the countdown (the AI's stick at rest), starts them together, and puts riders back after a reset at rest in sub-state 2; the AI pushes the stick forward at once (its input in state 6 isn't read). Anim 6 is drawn as the riding blend.

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x111408` | `rider_physics_step` | read | Runs the physics mode's step (table above). |
| `0x13D818` | `ride_ground_step` | read | Above. |
| `0x13C878` | `ground_spring` | read | The normal force (step 4). |
| `0x13C948` | `ground_push` | read | The forward push (step 4). |
| `0x13CCF0` | `ground_friction` | read | The forward friction (step 4). |
| `0x13D028` | `ground_side_grip` | read | The side grip (step 4). |
| `0x13D1B8` | `ground_probe` | read | The ground probe (step 11). |
| `0x12BE20` | `state_gate_enter` | read | State 6's entry (above). |
| `0x12BF68` | `state_gate` | read | State 6 (above). |
| `0x12C230` | `gate_wait` | read | Sub-state 0. |
| `0x12C408` | `gate_push_off` | read | Sub-state 1. |
| `0x12C0C0`, `0x12C130` | `gate_respawn_wait`, `gate_respawn_push` | read | Sub-states 2 and 3. |
| `0x12C028` | `race_go` | read | The race in state 5, and the rider's `+0xB30` (0) within its clock. |
| `0x111630`, `0x111728` | `rider_state_enter`, `rider_state_step` | read | Switch on the state (`machine+0xDE4`) to its entry or step; state objects at `machine+0x1C0` (0), `+0x1D0` (1), `+0x1F0` (2), `+0x200` (3), `+0x210` (4), `+0x230` (5), `+0x290` (6), `+0x2B0` (7), `+0x2C0` (8), `+0x350` (9), `+0x360` (10), `+0x370` (0xB), `+0x390` (0xC). |
| `0x3339C0` | `world_segment_hits` | read | A segment against the world: patches (by box, then `patch_segment_hit`) and the collision hulls (`0x334350`); up to n hits of 0x80 bytes. |
| `0x32B1A8` | `patch_segment_hit` | read | A segment against one patch's grid: 9 × 9 quads (fine) or 3 × 3 (coarse, query type 0), two flat triangles each, with a cache of the last quad hit. |
| `0x327498` | `patch_grid_cached` | read | The patch's 10 × 10 grid of points from a hash-table cache, built on a miss (`0x3276C8`). |
| `0x125970` | `rider_wind` | read | Course wind (step 1), for the human player only (`+0x874`): a speed w = min(c8788, the view's wind × c878c) and a direction (the view's angle into the 512-entry sine table at `0x5049B8`); with w past c8790 and the velocity along it short of w, a push of (w − v·dir) × c879c along it (the rider's `+0x6C0` vtable `+0x24`). The view objects at `0x4F9D90` (0xF0 bytes each) answer through their vtable `+0x17C`/`+0x174`; in a race the view's class (vtable `0x483770`) returns null from both (`0x2BC378`, `0x2BC370`): no wind. Not ported. |
| `0x11DFE0` | `rider_rotate` | read | `(angle, rider, axis)`: turns the root rotation `+0x120` by `angle` about `axis` (multiplied on the left), then `rider_sync_frame`. |
| `0x11E098` | `rider_sync_frame` | read | Step 17. |
| `0x11FEE8` | `rider_state` | read | The rider's state (`machine + 0xDE4`). |
| `0x1494C0`, `0x1493D8`, `0x148E68`, `0x148D80` | — | read | Rider stats 0, 1, 3, 3 (Data). |
| `0x14A0E0`, `0x14A080` | — | read | A character's flag (0–2) and class, from its record. |
| `0x11B3F8` | `rider_speed_cap` | read | The speed cap (Data). |
| `0x11FE98` | `rider_physics_mode` | read | `machine + 0xDE0`. |
| `0x11FE78`, `0x1112B8` | `rider_set_physics_mode` | read | Leave the old mode (`0x1112F8`), store, enter the new (`0x111380`). |
| `0x111380` | `phys_mode_enter` | read | The new mode's entry by `machine+0xDE0`: 0 `0x13C7A8`, 1 `0x1399E0`, 2 `0x136C40`, 3 none, 4 `0x13AD20` (folds the lean into the root, `rider_lean`, and clears it; [rails.md](rails.md)), 5 `0x138B48`. Only the rail's entry folds the lean; the take-off doesn't (`rider_lean` is otherwise called by `rider_pose` each frame, `rider_crash` and the stall's let-go). |
| `0x10FCD8` | `rider_machine_construct` | read | Builds the state machine: vtables for every state and mode, mode 6, state 0xE. |
| `0x139A20` | `ride_air_step` | read | Above. |
| `0x113648` | `air_predictor_step` | read | The flight, in fixed substeps with interpolation. |
| `0x1139A0` | `air_substep` | read | One 1/60 s flight step. |
| `0x121AA0` | `air_orient` | read | Turns the rider toward a landing normal and direction. |
| `0x113200`, `0x113618` | — | to read | The landing search and its restart. |
| `0x139C88` | `air_touchdown` | read | After each air step. With contact (`air_contact` ≥ 0.5) and the board moving into the ground (relative to its velocity): state 5 becomes 0xD; the flight predictor is reset (`0x113998`); a surface whose record float 17 is set, or a hit with flag 2, is a fall (`0x116120(rider, 0, 1)`). Otherwise it lifts the board out by any depth beyond the spring's long length, takes the hit's normal, ground velocity and object, stores the impact speed at `+0x770`, and **takes away record float 15's share of the speed into the ground, then any of it beyond float 16** (snow: all of it; powder: 64% or 50%, then above ~1,450–1,475). It sets the board's ground frame, surface and height. Landing upside down (the board's up against the normal), or a trick anim (categories 0x12–0x15) not finished, picks a crash anim (0x15E–0x165 by which board axis meets the ground; 0x169) and crashes (`0x10EB30`). A clean landing scores (`0x10E910`), switches to physics mode 0 and state 0 (or keeps state 2 while crouching), with anims 0x15C or 0x15D when the board lands tipped forward or back past a stat-scaled limit, and a hard-landing step (`0x13A968`) below an impact threshold. |
| `0x13AF28` | `rail_step` | read | Physics mode 4, object machine + 0xB0 (`+0x00` the rail's direction, `+0x10` the board's tilt, `+0x14` time on the rail, `+0x20` off-rail flag, `+0x24` the rail's id, `+0x50` the rider). Holds the speed to the cap; finds the rail within 300 cm of the board root (`0x334148`) and checks the board is still on it (`0x1086B8`). On it: lifts the board toward the rail along its up at up to 1,000 cm/s; turns the velocity toward the rail's direction at 30 /s keeping its speed; adds gravity of 980 cm/s² along the rail and boost × 2,450 along the travel; integrates (velocity first, then position); moves the rider sideways for the balance (`+0x22C`, the grind stance `+0x328`, the lateral offset and a stat), tilts the board toward a target angle at up to 300°·dt… and turns the rider with `air_orient`. Off it: a pop of 277.8 cm/s away from the rail (along it when the offset is along it). |
| `0x13A7B0` | `air_contact` | read | A segment of radius gp−0x71A4 along the rider's up through the board root bone, 200 cm each way, against the world: the hit's fraction along it; 0.5 or more means the ground is at or above the board. |
| `0x114130` | `rider_boost` | read | `(rider, held, pressed)`: with the button held and meter (`+0x2F8`) left, a boost `+0x2FC` that was 0 becomes 1 (meter > 2/3), 0.625 (> 1/3) or 0.25; then, unless `+0x2E8` is set, drain mode `+0x304` is 0 or the trick level `+0x2F4` is above 9, the meter loses 0.0015068 a tick. Released or empty: the boost is 0. |
| `0x1200D0` | `rider_meter_tick` | read | Each tick: counts down the timers `+0x2E8`, `+0x2EC`, `+0x2F0` (the last held in the air; at zero an event, `0x10E028(rider, 6)`). At trick level 10 (Uber) the meter is held full until `+0x2F0` runs out, then the level drops to 5 with 20 s on the timer. Otherwise by drain mode `+0x304`: 0 keeps the meter full, 1 drains 0.005 /s, 2 drains 0.024 /s (not in state 6). |
| `0x11B698` | `rider_construct` | read | The rider object's constructor: allocations (`RiderModel` load list, collision filters at `+0x860`/`+0x864`), `+0x434` = 0x31, `+0x308` = 1, `+0x30C` = 4,000 (the ground cap with Uber boost), `+0x310` = 0.18, `+0x304` = 1, stat points `+0xB34` = 0. |
| `0x114298` | `rider_ollie` | read | `(crouch, rider)`: the kick k = clamp(crouch² × f, 361.2, 708.4) with f = 361.2 + 0.357 × speed below 972 cm/s, else 708.4. Grinding, it's added along the board's up; otherwise along normalize(n + 0.2 × forward), except on upslopes steeper than 50° moving up, where part of the velocity is turned along the slope. Then: with the old normal under 70° and a kick that slowed a backwards ride, part of that is undone (by speed against the cap); off a near-vertical wall (old normal Z within ±0.05) the velocity into it is removed, the rider moved 4 cm out and slowed to 0.8; the speed is held to the cap; and unless on surfaces 11–13 the velocity keeps 0.694 if the jump comes within 0.539 s of touching down (machine+0x10, a tick count), rising to all of it 0.811 s later. A negative crouch marks a fall-off (no kick choice). Sets `+0x3C0` (the launch direction: the old ground normal `+0x380` made horizontal and normalized, X when it's flat; the camera's quarter-pipe pivot) and `+0x5A4` (the kick), `+0x5A8`. |
| `0x1158B8` | — | read | Snaps the D-pad trick direction (`+0x2A4`, `+0x2B0`) to eight directions and clears small values. |
| `0x1298C8` | `game_tick` | read | A tick counter: `[[[gp−0x848] + 0x84] + 0xC] + 8`. |
| `0x106848` | `rider_catch_rail` | read | Called first by the riding states: finds a rail near the board (`0x108A48`), keeps the velocity's component along it (at least a minimum speed; its vertical part scaled), picks the grind stance `+0x328` (1–4) from the board root's orientation against the rail, sets physics mode 4 (grinding, `0x13AF28`) and state 0xD, then 7, or 1 with anim 0x1A or 0x22. |
| `0x107578` | `rider_jump_to_target` | read | With the jump button: probes 300 ahead along the velocity (`0x334148`) for a target (a rail or lip, flags at the hit); if one is near and ahead, sets up a timed arc to it (0.5–1.5 s by speed, `0x138BA0`, `0x1329B0`), state 0xB and physics mode 5. In the air it needs vz above a minimum and the rider upright. |
