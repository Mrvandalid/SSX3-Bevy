# Crashes

What starts a wipeout, the crash state (8) and the tumble it rides (physics mode 2). Ported in `crates/ssx3-ride/src/crash.rs`.

## Starting a crash

`rider_crash` (`0x10EB30`, called with the crash anim) is reached from four places:

- **The touchdown** (`air_touchdown`, `0x139C88`), after the landing has taken its share of the speed into the ground (`docs/code/tricks.md`, the landing rules). The anim, with the rider's axes side, forward, up (`Rider+0x1A0`, `+0x1B0`, `+0x1C0`) against the ground normal n:
  - an Uber (category 0x14) before marker 2, or category 0x15 before marker 3: 0x169;
  - a grab start (0x12) between markers 0 and 2, a tweak (0x13) before marker 2, or up · n < 0: by the axis that meets the ground most. Forward: 0x162 (forward · n < 0, nose first), else 0x163. Up: 0x15E upside down; upright, `rand` & 1 picks 0x160 or 0x161, and above 2,222 cm/s `rand` & 3 picks 0x160, 0x161 or (2, 3) 0x15F. Side: 0x164 (side · n ≥ 0), else 0x165;
  - otherwise, without a board press (`+0x330`): up · the forward in the ground plane (`+0x3A0`) beyond 0.7 × (1 + 0.3 × a stat, `0x149120`) 0x15C, below −0.7 × the same 0x15D.
- **A hit** (`rider_hit_wall`, `0x105D98`): the collision response for the rider's body spheres (`RiderSphereTree`), from the air step (`air_body_collide`, `0x13AA48`: the deepest sphere contact pushes the rider out, takes the speed into it away plus max(into × c8e74, c8e78), and reports the point, the normal and the speed into it) and from the ground and rail steps (`0x1057B8`, `0x106F78`, `0x13C140`, `0x13F488`). Nothing in state 9; a surface whose record float 17 is set resets the rider (`rider_reset_to_path`). Tumbling (mode 2), it only marks the hit for the crash state (its object's `+0x314` = 1, the velocity at `+0x320`). Otherwise, unless handplanting (state 0xB), by the dominant axis of side · n, forward · n, up · n (the model matrix `+0x160`–`+0x180`), the contact's height h along up above the feet (`+0x190`) and the speed into it:
  - in the air against a wall (n.z ≤ 0.8): forward beyond 416.5 cm/s: forward · n ≥ 0 (backing into it) 0x154 or 0x155 (`rand` & 1); else h < 60 above 2,222 cm/s 0x156, otherwise `rand` % 6 (above 2,222 cm/s; else % 3) picks 0x15B, 0x157, 0x158, 0x15A, 0x159, 0x159. Up: 0x15E with up · n < 0, 0x15F upright in a grab (categories 0x12–0x15); none otherwise. Side beyond 833.3: 0x152 (side · n ≥ 0) or 0x153. An Uber (0x14, 0x15) turns any of them into 0x169;
  - in the air against a floor (n.z > 0.8): an Uber 0x169; else forward 0x163/0x162, up 0x15E upside down or 0x15F in a grab start or tweak, side 0x164/0x165 (no speed needed);
  - on the ground: f = up.z + 1 − |n.z| within 0.2–1.4; forward beyond 1,388.9 × f: backing in 0x14A/0x14B, nose first with h < 60 above 2,222 cm/s 0x14C, else `rand` % 6 (or % 3) picks 0x14E, 0x14F, 0x151, 0x14D, 0x150, 0x150; side beyond 2,083.2 × f 0x148/0x149; up: none.
  - No crash: the bounce (`0x108388`).
- **A knock** (`rider_knock`, `0x107E70`, skimmed): another rider's push. Not in state 10 or tumbling; the push (clamped) goes into the velocity; beyond a threshold (c81a0; c819c with a cheat flag at `0x5302D0` bit 5) a crash by the dominant axis (0x148/0x149 among others), else a bounce, with rivalry events (`0x10E228`/`0x10E3A8`, `0x10E2E8`/`0x10E468`).
- **The over-press** (`press_depth`, `0x130DD0`, 0x166 or 0x167; [presses.md](presses.md)) and **the ground post-step** (`0x13F178`): on the snow on surface 0x12, `rider_crash(0x168)` with the board root's position and the travel direction (surface 18 is on 484 patches, on locations 5, 11, 22, 30, 32, 35, 41, 42 and 48); on a surface whose record float 17 is set (none in a race) or with the material's flag 2 (`Rider+0x2D4`), `rider_reset_to_path` (kind 1). Off the ground, `rider_ollie(−1)` and physics mode 1. Then the body's collisions (`0x13F488`), `rider_contact`, a smoothed up `+0x390` (+ half the normal, normalised), the speed held to the cap, and `+0x75C` (speed / a constant, ≤ 1), `+0x754` |lean|, `+0x750` |brake| for the sounds.

`rider_crash` itself: an impact sound; the trick side (`trick_crash`, `0x119B08`: the crash count `+0x124` + 1, the points lost added to `+0x1A0`, and if the sequence had points the meter loses 0.25; the sequence and the combo end unpaid); the grind stance turned back if grinding (`+0x328` 3 or 4); the lean, the crouch and brake terms (`+0x1F0`–`+0x1F8`, `+0x208`–`+0x210`, `+0x250`–`+0x258`) and the board press (`+0x330`) zeroed; the crash anim posed once and the rider's frame moved so its root bone stays where it is; the anim played; state 8, physics mode 2.

## The crash state (`state_crash`, `0x12CB68`)

Its object: `+0x00` the phase, `+0x10`–`+0x4C` the root and board bones' transforms saved during the crash anim, `+0x50` the anim time saved with them, `+0x54` a hit flag with `+0x60` its velocity, `+0x70` the **recover meter**, `+0x80` the rider. Each tick: no boost (`rider_boost`); `ResetPath` (bit 12) resets to the path (`rider_reset_to_path`, kind 0). Outside phase 3 the meter falls by 0.00417 (to 0) and a press of `WipeoutRecover` (bit 13) adds 17/60 (8/60 at difficulty `Rider+0xB20` = 0, 34/60 at 2; a race plays at 1), with a HUD meter. At 1 the rider is *recovered*. The AI never presses it (`0x10B750`).

- **Phase 0, the crash anim** (`crash_phase_anim`, `0x12CD20`). While it plays, the root (`Rider+0x89C`) and board (`+0x8A4`) bones' transforms are saved as long as the time is below 0.95. At its end the tumble is launched (`phys_tumble_launch`, `0x136DE0`): the velocity is set to the root bone's motion since the save (its displacement × the clip's length / the time between), the normal part taken away on the ground; the spin vector (mode 2's `+0x30`) to twice its rotation over the same time; with category 0x17 (anim 0x168) the board flies off on its own (`0x136D40`). Then the tumble anim (`crash_pick_tumble`, `0x12DA88`), phase 1 in the air or 2 on the ground. Ground tumbles by crash anim: 0x148 → 0x16A, 0x149 → 0x16B, 0x14A → 0x16C, 0x14B → 0x170, 0x14C → 0x16E, 0x14D → 0x16F, 0x14E → 0x172, 0x14F → 0x173, 0x150 → 0x16D, 0x151 → 0x171; 0x152–0x15B the same but 0x157 → 0x173, 0x158 → 0x171, 0x159 → 0x16D, 0x15A → 0x16F, 0x15B → 0x172; 0x15C → 0x170, 0x15D → 0x171, 0x15E → 0x16C, 0x15F → 0x16E, 0x160 → 0x173, 0x161, 0x162 → 0x170, 0x163 → 0x172, 0x164 → 0x16B, 0x165 → 0x16A, 0x166 → 0x170, 0x167 → 0x172, 0x168 and 0x169 → 0x174. In the air each one's twin, 0xB on (0x175–0x17F).
- **The pace** (`crash_tumble_pace`, `0x12E528`, phases 1 and 2): a rolling tumble (category 0x1C) plays at |spin| × its clip's length / 2π, within 0.5–2 (a loop per turn of the body), at 2 once recovered; the sliding ones (0x1D, 0x19) at 1.
- **Phase 1, tumbling in the air** (`crash_phase_air`, `0x12D4E8`). A hit, once on the ground: on flat ground (n.z > 0.9) with the hit's velocity within about 26° of straight into it, the rider lies still (`crash_lie_still`, `0x12E010`: anim 0x19A, or 0x199 without the board, the frame moved to its root), only the velocity's normal part kept, phase 4; else a sliding tumble comes down (`crash_tumble_touchdown`, `0x12E468`: 0x17B–0x17F → 0x180–0x184) and a rolling one goes on along the ground from the same point of its loop (`crash_tumble_to_ground`, `0x12DD98`), phase 2. Without a hit, once the anim has come round (or always, sliding): recovered, the rider gets up in the air (`rider_recover_bonus`, then `crash_air_get_up`, `0x12DE80`: 0x175–0x17E → 0x18F–0x198), phase 3 (without the board: reset to the path); else on the ground the ground twin, phase 2.
- **Phase 2, tumbling along the ground** (`crash_phase_ground`, `0x12D160`). Sound by speed. A hit only makes a sound. Without the board below 27.8 cm/s: lie still, phase 4. Once the anim has come round (or always, sliding): the stop speed is 694.4 cm/s, 1,666.7 for a rolling tumble. Not recovered and faster than that (or without the board): in the air the air twin (`crash_tumble_to_air`, `0x12DCB0`), phase 1; else at the anim's end the ground loop (0x180–0x183 → 0x170–0x173). Otherwise, on surface 18 (or without the board): recovered, reset to the path; below 277.8 cm/s lie still, phase 4. Elsewhere: `rider_recover_bonus`, the get-up (`crash_get_up`, `0x12DF48`: 0x16A–0x16F → 0x185–0x18A, 0x170–0x173 and 0x180–0x183 → 0x18B–0x18E), phase 3.
- **Phase 3, getting up** (`crash_phase_get_up`, `0x12D848`), the tumble's physics still running. At the anim's end: on the ground, riding (anim 5, state 0, physics mode 0); in the air, the air state (`trick_takeoff_end` with the switch flag, anim 0x11F, state 5, physics mode 1).
- **Phase 4, lying still** (`crash_phase_respawn`, `0x12D9D8`): at the anim's end, or recovered, `rider_recover_bonus` and the reset to the path (`rider_reset_to_path`, `0x116120`, kind 2: the boost terms `+0x2E8`/`+0x2EC` cleared, state 9, physics mode 3: the reset, [rider.md](rider.md)).

`rider_recover_bonus` (`0x10F280`, with `trick_recover_bonus` `0x119BB0`): recovered by the button, a message (`trick_message` `0x117B88`, id 0x21, 1.5 s) and the meter + 0.1.

**The anims** (category, update kind, clip in `basic.afl`, frames): crashes 0x148–0x165 category 27, once, clips 395–424 (11, 13, 14, 15, 20, 14, 16, 15, 16, 14, 13, 13, 14, 13, 20, 12, 12, 13, 14, 12, 15, 14, 6, 15, 15, 15, 15, 16, 9, 11 frames), 0x166/0x167 clips 345/346 (30, 34), 0x168 category 23 clip 425 (11), 0x169 category 22 clip 426 (16), blend 0.1. Ground tumbles 0x16A–0x174, looping, clips 427–437 (20, 20, 30, 30, 30, 30, 20, 20, 30, 30, 20); air tumbles 0x175–0x17F, looping, clips 453–459, 461, 460, 462, 463 (25, 36, 30, 30, 30, 30, 25, 29, 23, 28, 25); in each run the first six are category 0x1C (rolling), the next four 0x1D (sliding), the last 0x19 (no board); blend 0.23. Touchdowns 0x180–0x184, once, clips 448–452 (16, 22, 16, 20, 15), category 0x1D (0x184: 0x19). Get-ups 0x185–0x18E, once, clips 438–447 (30, 26, 30, 31, 25, 31, 50, 37, 35, 40), category 30, no blend; in the air 0x18F–0x198, clips 464–470, 472, 471, 473 (31, 31, 30, 31, 25, 29, 31, 30, 24, 25). Lying still: 0x199 category 26 clip 474 (61), 0x19A category 31 clip 475 (31). None has an end behaviour.

## The tumble (physics mode 2, `phys_tumble`, `0x136E98`)

Its object (machine + 0x30): `+0x00` in the air, `+0x04` left the ground this step, `+0x30` the spin vector (rad/s), `+0x40` the rider. First the lost board (`phys_lost_board_fly`, `0x136F30`, only with `Rider+0x150` set): it flies on its own, its velocity (`+0x10`) gaining (−0.2 vx, −0.2 vy, −1,800) per second, held to 3,333 cm/s, its spin (`+0x20`) slowing by 0.5/s and turning its rotation (`Rider+0x140`). Then by the flag:

- **On the ground** (`phys_tumble_ground`, `0x137D18`). dt = `Rider+0x300` / 60. The spin vector's length eases toward the speed × 0.0125 (a roll of 80 cm radius) at 5/s (when above 0.001). The velocity relative to the ground's (`+0x3D0`) in the ground plane gives the speed s; the drag k = 3 × the surface's friction curve at s × 0.036 + 1.5 (record floats 36–43); below 1,111.1 cm/s, without the board or in a sliding tumble, k moves toward 40 by (1 − 0.0009 s)⁴. The acceleration is (0, 0, −1,800) − min(k × clamp(n.z + 0.3, 0, 1), 1/dt) × that planar velocity; the position takes the old velocity, then the velocity the acceleration, held to 3,333.3 cm/s. The rider turns toward its forward + 0.0036 × the velocity (`air_orient` with 2·m and 6.63·m: at min(2 × the angle, 6.63) rad/s). The ground probe (`0x138960`): none, and the rider is in the air (the flight predictor started, `0x1135B8`). Otherwise the normal, the surface, the ground point and its velocity are taken, and the height d above it compared with the surface's spring length × the model's scale (record float 6 × `+0x140`): deeper than that, the speed into the ground goes and the rider is put back to that depth; in between, the velocity gains n × dt × (−2,700 d / that length − its normal part); above 10 cm, the speed into the ground goes and the rider is in the air. A surface with record float 17 set, or a material with flag 2, resets to the path.
- **In the air** (`phys_tumble_air`, `0x137750`): the flight (`air_predictor_step`), turning toward the predicted landing as a jump does; the spin vector slows by 1.5/s.

## The port

`crash.rs` transcribes the choices, the phases, the recover meter, the anims and the pace; `Board::tumble` the physics (the spring at the surface's length × 0.85); `Tricks` the meter's −0.25 and +0.1 and the combo's end. The jump button is the recover button. Departures:

- the tumble's start keeps the slide's velocity and sets the spin to the speed it settles to, where the game takes both from the root bone's motion over the crash anim (the port's ride crate has no anim data);
- the port has one body sphere (90 cm up, 35 cm across), so in the air a bank the board could land on (n.z ≥ `land_min_nz`) does not crash it: the game's board touches down on it first;
- the reset on flagged materials (the port's collision has no material flags; touching a reset hull counts as one, kind 1), no knocks, no `ResetPath` while down;
- the reset to the path (state 9: `Board::reset_to_path`, `Board::place_on_path`, `Race`) places the rider as `rider_path_update` does (`race::reset_point`: of the six AI paths nearest by their boxes, the one with the least sum of squared distances to its nearest point and the point 796 cm on; that point and its segment's direction), except that the port's own resets (stuck, lost, long in the air) and a game reset within 50 m of the last one move on along the race line (5 m, more each time; a safety net for riders the port leaves stuck), the ground searched from 2 m above (the game's segment runs up from 70 m below); the game crate's fade is white and follows the progress (the game's own times and blend not read);
- `rand` is a hash of the rider's position.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x10EB30` | `rider_crash` | read | Above. |
| `0x119B08` | `trick_crash` | read | The crash's trick side: counts, meter −0.25 if the sequence had points, sequence and combo reset. |
| `0x10F280` | `rider_recover_bonus` | read | Meter + `trick_recover_bonus`. |
| `0x119BB0` | `trick_recover_bonus` | read | Recovered: message 0x21 and 0.1; else 0. |
| `0x117B88` | `trick_message` | skim | Queues a HUD message (0x9C-byte entries at the trick object's `+0x1B0`). |
| `0x116120` | `rider_reset_to_path` | read | `(rider, request, kind)`: with the request (the pad's `ResetPath`, kind 0: the reset button or the AI's own) or a kind (1 a reset material, 2 a crash, 4 …): boost terms cleared, kinds 1 and 4 show a message (`0x11A088`, id 0x33); object `+0x350` = kind ≠ 0; state 9, physics mode 3; HUD. Returns 1 if it reset. |
| `0x12CB68` | `state_crash` | read | State 8. |
| `0x12CD20` | `crash_phase_anim` | read | Phase 0. |
| `0x12D4E8` | `crash_phase_air` | read | Phase 1. |
| `0x12D160` | `crash_phase_ground` | read | Phase 2. |
| `0x12D848` | `crash_phase_get_up` | read | Phase 3. |
| `0x12D9D8` | `crash_phase_respawn` | read | Phase 4. |
| `0x12E690` | `state_crash_leave` | read | Leaving state 8 (`rider_state_leave`): on even game ticks, for the human player, reaction 4 (`rider_reaction`, [rails.md](rails.md)) and a voice line (`0x2A0000`). |
| `0x12DA88` | `crash_pick_tumble` | read | The tumble for the crash anim. |
| `0x12DCB0` | `crash_tumble_to_air` | read | Ground tumble → its air twin. |
| `0x12DD98` | `crash_tumble_to_ground` | read | Air tumble or touchdown → the ground loop. |
| `0x12DE80` | `crash_air_get_up` | read | Air tumble → its get-up. |
| `0x12DF48` | `crash_get_up` | read | Ground tumble → its get-up. |
| `0x12E010` | `crash_lie_still` | read | Anim 0x199/0x19A, the frame moved to the root bone. |
| `0x12E468` | `crash_tumble_touchdown` | read | Sliding air tumble → its touchdown. |
| `0x12E528` | `crash_tumble_pace` | read | The tumble anim's rate. |
| `0x136E98` | `phys_tumble` | read | Physics mode 2. |
| `0x136DE0` | `phys_tumble_launch` | read | Sets the spin and velocity; on the ground drops the normal part. |
| `0x136F30` | `phys_lost_board_fly` | read | The lost board's flight. |
| `0x137D18` | `phys_tumble_ground` | read | Above. |
| `0x137750` | `phys_tumble_air` | read | Above. |
| `0x105D98` | `rider_hit_wall` | read | The collision response's crash rules. |
| `0x13AA48` | `air_body_collide` | read | The air step's body-sphere collision. |
| `0x13F488` | `ground_body_collide` | read | The ground post-step's: skipped in state 9, and off the ground while within 50 cm of its path (and its height); the sphere tree's deepest contact: a wall leaning over (its normal against the ground normal, but not a ceiling, −0.9999) is taken square to the ground normal; pushed out by 1.1 × the depth; moving into it (relative to the hit object), the velocity gains the normal × (the speed into it + max(0.05 × it, 27.8)); `rider_hit_wall` with the point, the direction of travel and the normal. |
| `0x107E70` | `rider_knock` | read | A push from another rider ([rivals.md](rivals.md)). |
