# Rails

Catching a rail, the grind state (7) and the rail step (physics mode 4). Ported in `crates/ssx3-ride/src/board.rs` (the catch and the step) and `ssx3_ride::race` (the AI's controls).

## The catch (`rider_catch_rail`, `0x106848`)

Called first by the riding, falling (4), air (5) and stall (0xB) states. **Finding a rail** (`rail_find`, `0x108A48`), only in physics modes 0 and 1: the nearest rail point within 300 cm (`0x334148`, the rider's sphere tree) of the board bone's position (`Rider+0x8A0`, plus an offset `+0x9D0`); faster than 0.001 cm/s, the point may not lie behind the board by more than 0.2 s of its travel ((point − board) · velocity ≥ −0.2 × speed); not during a grab start between markers 0 and 2, nor a tweak or Uber (categories 0x13, 0x14) before marker 2; then the board must reach it (`rail_in_reach`, `0x1086B8`).

**The reach** is a capsule around the board: the segment along the board bone's X axis (its length) through its position, out to ±(L − r), with radius r. With c = `Rider+0x25C`: r = 50c + 30(1 − c), L = 170c + 100(1 − c) (50 in place of 100 during a board press). The rail point is in reach if its distance to the segment is at most r; failing that, where the rail's line passes closest to the segment (if they aren't parallel) the nearest rail point there must be within r. `+0x25C` is one of the smoothed values (value, rate `+0x260`, target `+0x264`): entering physics mode 0 (`0x13C5A0`) sets it to −0.25 aiming at 1 by 1/30 a tick (so just after touching down the capsule is small, r 25 cm and ±57.5 cm, and in 0.6 s grows to r 50 cm and ±120 cm); entering mode 4 (`0x13AD20`) aims it at 0 by 0.05 a tick; the rail step holds it at 2 for the first 0.6 s on a rail (r 70 cm, ±170 cm). In the air it keeps moving toward its last target.

**On catching**: the rail direction is taken the way the velocity runs along it; the speed along it, at least 555.6 cm/s but no more than the speed, becomes the velocity along the rail, its vertical part × 0.1. A moving rail gets told. The **grind stance** `+0x328` from the board bone's axes (X along the board, Y up, Z across) against the rail direction d, θ = atan2(Z·d, X·d): in state 1 (a board press) 1 or 2 by the stance flag; otherwise, without a press: in state 0xC, 3; with the board's Y pointing down, 4 if Z·d < 0 else 3; else 2 beyond 150°, 1 within 30°, 4 below −30°, else 3. With a press: 1 within 90°, else 2. So 1 is a 50-50 nose first, 2 tail first, 3 and 4 the board across the rail. The surface is taken; from the air the jump lands (`rider_land_tricks`), from the ground the sequence ends (`trick_land`). Physics mode 4. From states 0, 4, 5 and 0xB: state 0xD, then the rider faces along the rail (`rail_face`, `0x115358`: in stance 2 its frame turns 180° and the stance flag is set, in 1 the flag is cleared the same way, in 3 or 4 it is cleared and the frame turns −90° or +90° with the model's root turned back the other way, so the board stays across the rail); without a press state 7 (`state_grind_enter`, `0x1326C8`: from the air the catch anims 0x44, 0x46, 0x45 by stance 1/2, 3, 4, else straight to the grind anims 0x12, 0x13, 0x14), with one anim 0x1A or 0x22 and state 1. Otherwise (already on a rail), a change from stance 3 or 4 turns the frame back and faces the rider anew. Last, the rail step's object is set up (`rail_step_enter`, `0x13ADC0`): its yaw `+0x1C` is the rider's forward against the rail, atan2(forward · (rail up × d), forward · d), within ±45°.

## The grind state (`state_grind`, `0x131D30`)

Its object: `+0x00` the rail spin's total, `+0x04` the trick button last held, `+0x08` the rider. Entered (`0x131D08`) with `+0x00` = 0, `+0x04` = −1, `Rider+0x360` = 0, `+0x200` 1/15, `+0x204` 0. The pad word (`player_make_input` for state 7): bit 12 `ResetPath`, 13 a jump press, 14 the jump held, 15/16 boost, bits 17–24 the trick button index (−1 none), 25–30 `RailBalance`, word 1 bits 0–5 `RailSpin`, 6–11 `BoardPress`. Each tick:

1. `ResetPath` resets to the path.
2. Off the rail (physics mode 1, set by the rail step's post-step): once a rail spin's anim (category 14) has passed marker 0, the sequence goes on (`0x115640`) and the rider falls: state 5 with `RailSpin` held, else 4.
3. The jump (`0x1162C8`): a press, or on the first tick the jump still held, goes to state 2 (crouching, still grinding); `Rider+0x360` = 1 after the first tick.
4. A trick button while the trick level's timer `+0x2F0` runs (and Ubers are allowed, `+0xB2C` bit 1): the Uber grind (state 0xC, the button in its object `+0x394`). Otherwise a changed button only shows a hint.
5. Boost; the **balance** (`0x113F38`): `+0x22C` aims at `RailBalance` at clamp(7 × |stick − balance|, 0.1, 8) / 60 a tick; no crouch; the layer-1 glances and taunts (`0x115B58`, `0x115D48`, cosmetic).
6. With a rail spin playing (category 14): past its marker 0, `BoardPress` may press (below), else `RailSpin` spins again. Otherwise `BoardPress` may press (`0x1161D0`: only in stance 1 or 2, and on the ground only moving forward: nose (positive, anim 0x18, `+0x330` = 1) or tail (0x20, 2), state 1); `RailSpin` (or `BoardPress` alone) spins; with neither, the grind anim's blend `+0x238` aims at clamp(1.2 × the rail step's offset share `+0x18`, ±1) at 1/15 a tick (at 0 during a landing anim), and the grind anim plays: 0x14 in stance 4, 0x13 in 3, else 0x12. A spin sets the blend's target to 0.

**Rail spins** (`rail_spin`, `0x132060`): a quarter turn of the stance and its anim, the spin total ± π/2, scored as a spin (`0x119918`: the rail kind `trick+0x20` = the stance, then `trick_set_spin` with the total), and the rider faced anew (`0x116930`). With `RailSpin` negative (the total − π/2): 1 → 3 (anim 0x31, the model's root at +90°), 3 → 2 (0x33, −180°, flag set), 2 → 4 (0x35, −90°, flag cleared), 4 → 1 (0x36, 0°); positive (+ π/2): 1 → 4 (0x32, −90°), 4 → 2 (0x36, −180°, flag set), 2 → 3 (0x34, +90°, flag cleared), 3 → 1 (0x33, 0°). Changing the flag negates the grind blend and its target.

**The grind anims** (update kind 5, three-clip lean blend by `+0x238`, negated with the stance flag; `docs/code/anim.md`): 0x12 clips (212, 210, 211) for (negative, centre, positive), 0x13 (215, 213, 214), 0x14 (218, 216, 217); category 15, blend 0.23. Catch anims 0x44, 0x45, 0x46: clips 157, 158, 159 (26 frames), category 10, end behaviour 6. Rail spins 0x31–0x36: clips 219–224 (20, 20, 20, 22, 20, 20 frames; marker 0 at frame 11, 11, 9, 9, 11, 8), category 14, end behaviour 6.

**The AI on a rail** (`ai_grind`, `0x10AED8`): at a jump event (taken and wanted) it presses both jump bits and plans the jump; otherwise its balance is clamp(2 × the rider's side axis z (`+0x1A8`), ±1), pressed beyond 0.1; in stance 1 or 2, unless a rail spin is playing, it holds `RailSpin` the way opposite its planned spin (`+0xE38`: −1 if it is ≥ 0); a speed event with the speed below the desired one − 138.9 boosts. All trick bits read −1.

## Uber grinds (state 0xC, `state_uber_grind`, `0x136508`)

A trick button on a rail while the trick level's timer runs (`rail_uber_check`) starts one by the button's index (only the single buttons have one: the table at `0x459C38`, 9 words each). Entering (`state_uber_grind_enter`, `0x136268`): the model's root turned to face across the rail (as grind stance 3; from stance 2 the stance flag is cleared), the start anim by the grind stance (4, 3, 2, 1: words 0–3), the piece started (`trick_uber_grind_start`, `0x119938`: `trick+0x70` the kind (word 8), `+0x20` and `+0x0C` the grind stance, `+0x6C` the time held from 0, 500 points a second), grind stance 3, phase 0. Each tick: `ResetPath`; a rail catch plays word 6's anim (in phase 1); boost; the balance; no crouch. Phase 0: the grind blend aims at 0 (3.5/s); at the start anim's end the hold (word 4, looping), phase 1. Phase 1, while the same button is held (on the snow it ends): on a rail the blend aims at the rail step's offset share (3.5/s), and the hold plays below 0.1 of blend, else the held pose (word 5: update kind 10, `0x1042E0`, one clip by the blend's sign scrubbed by its size); the button let go or changed: the end anim (word 7), phase 2. Phase 2: the blend aims at 0; past the end anim's marker 0 (category 0x15), back to the grind (or riding, or the air); the piece ends (`trick_uber_grind_end`, `0x119958`: the Uber counts, the sequence ends and restarts keeping the rail's kind and distance), and the trick level rises by one (to 10, with 60 s). Its name: the rail's kind word (the stance it started in) and the trick's ("Handstand", "Edge Grind", "Butt Stand", "Foot Surf"). The rail step holds the yaw at 0 meanwhile.

| Button | Trick | Starts (stance 4, 3, 2, 1) | Hold | Pose (+, −) | End (marker 0) |
|---|---|---|---|---|---|
| L1 | Handstand | 0xD5–0xD8: clips 347, 350, 349, 348 | 0xD9: 351 (72 frames) | 0xDA: 352, 353 | 0xDC: 354 (19) |
| L2 | Edge Grind | 0xDD–0xE0: 356, 359, 358, 357 | 0xE1: 360 (95) | 0xE2: 361, 362 | 0xE4: 363 (19) |
| R1 | Butt Stand | 0xE5–0xE8: 365, 368, 367, 366 | 0xE9: 369 (35) | 0xEA: 370, 371 | 0xEC: 372 (15) |
| R2 | Foot Surf | 0xED–0xF0: 374, 377, 376, 375 | 0xF1: 378 (54) | 0xF2: 379, 380 | 0xF4: 381 (14) |

All category 21 (0x15), blend 0.23; the ends' end behaviour 8 (to anim 0x13). The port's `Tricks::uber_grind_step` runs them for the player (the AI never presses a trick button on a rail).

## The rail step (`rail_step`, `0x13AF28`, physics mode 4)

Its object (machine + 0xB0): `+0x00` the rail direction, `+0x10` the tilt, `+0x14` time on the rail, `+0x18` the offset share, `+0x1C` the yaw, `+0x20` off the rail, `+0x24` the rail's id, `+0x50` the rider. dt = `+0x300` / 60. In state 0xC the yaw is 0. The speed is held to the cap `+0x2E4`. Off (`+0x20` = 1) unless the following finds the rail:

1. The nearest rail point within 300 cm of the board bone: none, and nothing else happens. Otherwise its rail id, the surface, the point and the rail's velocity are taken; a speed factor q = 0.0009 × speed (0.5 below 555.6 cm/s); in the first 0.6 s `+0x25C` = 2.
2. In reach (`rail_in_reach`): on, time + dt. The rail direction d is the one the velocity (relative to the rail's) runs along. The board's offset from the rail point along the rider's side (`+0x1A0`) is o, along its up u: the rider rises toward the rail along its up by u, at most 1,000 cm/s. The velocity turns toward d at 30/s keeping its speed: v' = 30 dt × |v·d| d + (1 − 30 dt) v, rescaled to |v|. Gravity's part along the rail, −980 × d.z, and boost × 2,450 (× −1 if stopped) along d are added; then the position takes the new velocity.
3. **The drift**: across the rail by (b × p × 180 − o' × k × m) cm/s along the rider's side, with b the balance `+0x22C` (negated upside down), p = q within 0.5–2, m = 1/q² within 1–4, and k: −5 in the first 0.6 s or on a rail steeper than 0.92 (d.z), otherwise 0.3 (stance 1, 2) or 1.8 (3, 4), doubled on a rail flagged 4, else −1 within 2.5 cm of the rail; then ÷ (1 + 1.65 × a balance stat, `0x149208`). o' is o, held within ±20 when k ≥ 0. So near the rail it is drawn in, and beyond 2.5 cm pushed out unless the balance holds it. Upside down within 20 cm the drift is at least 360 cm/s outward.
4. **The tilt**: the offset share s = o/70 (stance 3, 4) or o/30, within ±1, kept at `+0x18`; the tilt aims at s × 30° (or 20°), negated upside down, at up to 300 rad/s (at once); the yaw is held within ±40° (or ±20°). The rail's up (`rail_up`, `0x13BD80`): the world up made square to d (flipped to the rider's side), or on a rail steeper than 0.92 one from the rider's up; it becomes the ground normal `+0x370`. The rider turns (`air_orient`, at a fraction 15·w + (1 − w) with w = (forward target · forward)/2 + 1/2, uncapped) toward that up tilted about d by the tilt, and a forward along d turned by the yaw.
5. Out of reach: a pop of 277.8 cm/s away from the rail (along d when the offset lies mostly along it, or when moving toward the rail, square to the velocity).

**The post-step** (`0x13BFA8`): off the rail, the balance aims at 0 (1/30 a tick) and `rider_ollie(−1)`: no kick but 0.163 cm/s along the up, the jump's start (`trick_takeoff_end`); the body's collisions (`0x13C140`); then still in mode 4, mode 1 (the air). The speed is held to the cap.

**On the rail, the ollie** (`rider_ollie` in mode 4): the kick (crouch² × the speed factor, 361.2–708.4 cm/s) along the rider's up.

## The port

`Board` keeps the rail last found, the step's state (`Grind`: direction, time, tilt, offset share, yaw, grind stance) and the smoothed balance, grind blend and reach; the catch, the reach, the stance, the speed rules, the drift with its balance, the tilt and the frame turning toward the rail (`air_orient`'s rates) are the game's. The player's balance is the stick; the AI's is twice its side axis's z. Departures: the board's axis in the reach and the stance is the board's frame turned by the drawn spin and flip; no moving rails, no rail flag 4 (its doubled push: the port's rails have no flags), no board-bone offset (`+0x9D0`); at a boardslide catch the frame turns whichever quarter brings it nearer the rail; board presses (`docs/code/presses.md`) and Uber grinds are in.

**Scoring and names** (`trick_land`, `0x119D40`, at the catch; `trick_takeoff_end`, `0x119E38`, on leaving): the catch ends the jump (its name ending "To Rail") and starts the rail's own piece with the grind stance as its kind (`trick+0x20`) and the switch flag (`trick+0x00`); `trick_tick` adds 50 points a metre along it (and its milestones); each rail spin sets the kind to the new stance and its total as the spin (`trick_set_spin`: 1,000 points a turn). Leaving the rail scores the piece (no combo timer: the combo waits for the next landing) and the next jump's name starts "Rail To" ("Rail To Switch" riding switch). The piece's descriptor (`trick_descriptor`'s rail branch): 50 cm or less is a "Bonk"; otherwise the kind (1 "50/50 Rail", 2 "Switch 50/50 Rail", swapped for a goofy rider, 3 "FS Rail", 4 "BS Rail", words at `0x43CD18`) and the rail spin's half turns (the total negated if the piece started switch; "180" … "1800" at `0x43CD30`), the first words of the name. The descriptor's other rail-era fields: `trick+0x70` an Uber grind ("Handstand", "Edge Grind", "Butt Stand", "Foot Surf", `0x43CEB8`), `+0x7C` "Handplant"/"Handspring" (`0x43CED0`), `+0x28` a press by its duration and spins ("Nose Press", "Tail Press", "Nose Slide", "Tail Slide", the butters to "Sweet Butter", `0x43CEE0`).

In the port the rail spins (`Tricks::rail_spin`, the D-pad on a rail), their anims and scoring, the rail piece's name and the "Rail To"/"To Rail" words are the game's; the AI spins into a boardslide against its planned spin.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x106848` | `rider_catch_rail` | read | Above. |
| `0x108A48` | `rail_find` | read | The nearest rail in reach, not behind, not mid-grab. |
| `0x1086B8` | `rail_in_reach` | read | The board's capsule against the rail. |
| `0x115358` | `rail_face` | read | Faces the rider along the rail by stance. |
| `0x1326C8` | `state_grind_enter` | read | The catch or grind anim. |
| `0x13ADC0` | `rail_step_enter` | read | The yaw at the catch. |
| `0x131D08` | — | read | State 7's entry. |
| `0x131D30` | `state_grind` | read | State 7. |
| `0x132770` | — | read | Off the rail: to state 4 or 5. |
| `0x1162C8` | `rider_rail_jump` | read | To the crouch on a rail. |
| `0x132620` | `rail_uber_check` | read | A trick button with the trick level's timer: the Uber grind. |
| `0x113F38` | `rider_aim_balance` | read | The balance's target and rate. |
| `0x1161D0` | `rider_board_press` | read | Nose or tail press (state 1). |
| `0x132060` | `rail_spin` | read | A quarter turn of the grind stance. |
| `0x119918` | `trick_rail_spin` | read | The rail kind, then `trick_set_spin`. |
| `0x119A38` | — | read | The rail state's sequence restart (keeps the spin total, kind and distance). |
| `0x115B58` | `rider_reaction` | read | Layer-1 reactions. A pending kind (`Rider+0x358`) and the tick it may play from (`+0x354`, the game tick + delay × 60), set by `0x10E028(delay, rider, kind)`: landing (`rider_land_tricks`) on the ground 3 when the run's combo-trick total (`trick+0x134`) grew (a combo paid), else 2 when `trick+0x114` grew (by the sequence's `+0x54`), else 1 when `0x149778(stats, rider, the run score gained)` says so; a gain that fills the meter (`rider_meter_add`) 5; the trick level's timer running out (`rider_meter_tick`) 6; the finish (state 10) 1 when through to the next heat, else 4; `0x12E690` 4. Each tick, unless layer 2 plays a category-5 or landing (10) anim or layer 1 is busy: within 179 ticks of its tick, kinds 1 and 2 anim 0x13B (clips 23–27, a variant by character) with the bone mask `Rider+0x8C8` and a voice line (`0x29FCA8`, 0 or 1), 3 the same without the voice, 4 anim 0x13A (clips 18–22) masked, 5 and 6 anim 0x13E (clip 72) when riding (state 0) with the anim lean under 0.75; then the kind is cleared (also once 179 ticks have passed). Their records: layer 1, fades 0.23 and 0.33 s. Cosmetic; not ported. |
| `0x115D48` | — | skim | Layer-1 glances at nearby riders (anims 0x13C–0x141). |
| `0x13AF28` | `rail_step` | read | Physics mode 4. |
| `0x13AD20` | — | read | Mode 4's entry: the lean, brake and crouch terms zeroed, `+0x25C` aimed at 0. |
| `0x13BD80` | `rail_up` | read | The rail's up. |
| `0x13BFA8` | `rail_post_step` | read | Mode 4's post-step. |
| `0x10AED8` | `ai_grind` | read | The AI's controls on a rail. |
| `0x136508` | `state_uber_grind` | read | State 0xC. |
| `0x136268` | `state_uber_grind_enter` | read | Its entry. |
| `0x119938` | `trick_uber_grind_start` | read | The piece's start. |
| `0x119958` | `trick_uber_grind_end` | read | The piece's end. |
| `0x1042E0`, `0x103BE0` | `anim_kind_pose`, `anim_kind_signed_scrub` | read | Update kind 10: one of two clips by a value's sign, scrubbed by its size. |
| `0x12F730` | `state_fall` | read | State 4: the lean, crouch and brake ease to 0 (catching rails, jumping to targets), then the air idle and state 5. |
