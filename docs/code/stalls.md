# Stalls and handplants

The `Handplant` button (Circle) held near a stall spot ahead carries the rider to it on a timed arc, where it plants (held: a **Handplant**, balanced on the stick) or springs off at once (a **Handspring**), then drops away. State 0xB with physics mode 5. Ported in `crates/ssx3-rider/src/stall.rs`.

## The jump to the spot (`rider_jump_to_target`, `0x107578`)

Called by the riding (`state_ride_input`), falling (`state_fall`) and air (`state_air_input`) states while the pad's `Handplant` bit (13) is set. In the air (physics mode 1) it needs the vertical speed at least −555.6 cm/s, the rider not upside down (`Rider+0x188` ≥ 0) and no grab anim (layer-2 category 0x12–0x14). The search (`world_spline_nearest`, `0x334148`, radius 300, mask 2): the nearest point of a spline flagged as a stall spot (the spline's object `+0x68` → `+0x1C` & 2; rails are mask 1) within 300 cm of the point 300 cm ahead of the root, along the velocity (or the forward below 27.8 cm/s). It's refused when the spot runs steeper than 0.9 (|tangent z|), lies farther than 300 cm from that point, or behind (velocity · (spot − root) < 0). The arc's time is T = 1,388.9 / max(speed, 277.8) held to 0.5–1.5 s, the tangent turned to the velocity's way; state 0xD (cleared), the arc set up with T/2 (`phys_arc_setup`, `0x138BA0`), the stall state with T/2 (`state_stall_setup`, `0x1329B0`), state 0xB and physics mode 5.

**Which splines are spots:** flag 2, from the location's scripts ([world.md](../formats/world.md) §6): the `handplant` splines, the half-pipes' `top_curve` lips, and almost every rail (2,297 splines are rails and spots; `non_plantable_rails` aren't spots). So a handplant can be done on a rail. Ported (`ssx3_rider::rail::from_world` with `STALL_SPOT`; a RailModifier's spline flagged 2 moves with its object here too).

**Flagged spots** (the arc's `+0x90`, the stall's `+0x0C`): `phys_arc_setup` and `state_stall_setup` (`0x1329B0`) take bit 0 of the flags (`+0x1C`) of the spline the search hit (the hit's `+0x58`, [world.md](world.md) *The nearest point of a spline segment*), the rail flag: **a spot that is a rail too is flagged**. So the 2,297 spots that are rails (the lips, logs, most rails) are flagged, with phase 6 and the harder launches, and the 146 spots only (`railhand`, `handplant`) aren't. Ported (`stall::Target::flagged`).

## The arc (physics mode 5: `phys_arc_setup` `0x138BA0`, `phys_arc_step` `0x1391A8`)

Its object at `machine+0x110`: the start (the root), a launch velocity (`+0x10`, zero until the stall's way off is known: `arc_launch` below), the spot's tangent and point, the unit direction from the head (bone `Rider+0x8A8`, as the last pose left it) to the spot (`+0x40`), the time T/2 (`+0x84`) and time so far (`+0x88`), v · tangent, the spot's flag bit 0 (`+0x90`), and the turn: the rider's rotation is turned upright (its up onto Z), then about Z so that its forward lies along the spot's horizontal tangent, forward or back, whichever is nearer; `+0x94` = facing back, xor the stance flag (`Rider+0x320`). The turn is stored as an axis and a rate (the angle / T/2).

Each step, after the state step (`state_stall_input` first, so a let-go's `rider_lean` moves the root only for the arc to put it back on the spot; ported 2026-10-12): the time advances by `Rider+0x300` / 60; until it reaches T/2, with f the fraction, the root = start + (start − spot) × f(f − 2) (eased out: fast first, arriving at rest) and the rotation turns by the rate; then the root sits on the spot with no velocity. While the launch velocity is zero, `arc_launch` (`0x139548`) is asked for one; once it gives one (phases 3–6), the flight predictor is set up from 5 cm above the spot with it (up to 8 searches) for the drop, and from then on, with a landing predicted whose normal points along the launch, the rider turns toward it (`air_orient`). The mode's entry (`arc_enter`, `0x138B48`) sets the velocity to (spot − root) / (T/2), the arc's average.

**The launch** (`arc_launch`, `0x139548`; the mode's leave `arc_leave`, `0x139178`, computes it if still zero and **gives it to the rider as its velocity**). By the phase (`Rider+0x32C`), with t the spot's tangent, s = normalize(Z × t) (the horizontal across the spot) and 27.78 cm/s = 1 km/h:

| Phase | Launch velocity |
|---|---|
| 3, Handspring | t × 0.7 × (v · t at the jump, `+0x8C`) − s × 2 km/h (15 on a flagged spot), s turned round when s · `+0x40` (head to spot) < 0; its upward part then set (not added) to 0, 10 km/h flagged (re-read 2026-10-12: the port had signed s by root to spot and added the upward part) |
| 4, off one way | s × 5 km/h (15 flagged), s signed toward that direction; upward 0 (5 km/h flagged) |
| 5, off the other | the same with s signed away from it |
| 6, off upright (flagged spot) | t × 833.3 cm/s, its upward part + 416.7 |
| 1, 2 | none (the arc keeps waiting) |

So a stall ends with a push off the spot, not a drop at rest; a Handspring carries 70% of the speed along the spot that the rider jumped in with.

## The stall state (0xB, `state_stall_input` `0x132A30`)

Its object at `machine+0x370`: `+0x00` time, `+0x04` the stick smoothed, `+0x08` fast (over 2,222.2 cm/s at the jump), `+0x0C` the spot's flag bit 0, `+0x10` facing back (`+0x94` above). The phase is `Rider+0x32C`; anims by phase and the facing flag from the table at `0x459BC8` (`stall_play_anim`, `0x132FB8`; flagged ones turn the rider 180° about its up as they start, the controller's root offset by π):

| Phase | Anim (facing / back) | Clips | |
|---|---|---|---|
| 1 reaching the spot | 0x2C / 0x27 | 389 / 383 (21 frames) | at its end: 2 with the button still held and not fast, else 3 |
| 2 held | 0x2D / 0x28 (update kind 9) | (391, 390) / (385, 384) | the pose by the balance's sign, scrubbed by its size (`anim_kind_handplant`, `0x104660`) |
| 3 a Handspring | 0x2E / 0x29, turning | 392 / 386 | |
| 4 off, leaning one way | 0x2F / 0x2A | 393 / 387, marker 1 at frames 17 / 16 | |
| 5 off, the other | 0x30 / 0x2B, turning | 394 / 388, marker 1 at 22 / 21 | |
| 6 off upright, flagged spot | as 4 | | |

- **Phase 1**: the reach anim plays at the rate that makes it last the arc (`state_stall_enter`: its length / T/2, so the rider plants as it arrives; ported); at its end, `trick_stall_start` (`0x119BF0`) with kind 1 (phase 2) or 2 (phase 3): `trick+0x7C` the kind, `+0x30` −1, `+0x78` 0, the accumulator `+0x14` + 0.05 (500 points).
- **Phase 2**: the time runs; with the button held and the tilt (`Rider+0x250`) under 1 either way, `HandplantBalance` (the stick, negated with the stance flag and when facing back) is the target of the balance `+0x244` at 5/s (it poses the anim), and the state's `+0x04` follows it at 3/s. The tilt aims at −1 or 1 by `+0x04`'s sign; with it at rest, after 0.5 s (or once the tilt has moved) toward its own sign; at ((5.5k + 1.5(1 − k)) × |tilt| + (4k + (1 − k)) × (1 − |tilt|)) a second, k = min(1, time × 0.2): the plant grows harder to hold over 5 s. Let go, or the tilt at ±1: phase 6 if the spot is flagged and |tilt| < 0.25, else 4 with the tilt below −0.05, else 5; the lean goes into the root (`rider_lean`) and the lean, pitch and tilt fields are cleared.
- **Phases 3–6** (read 2026-10-09): on the phase's first step (the step after it was set), still in mode 5, the stall ends (`trick_stall_end`, `0x119C38`: `trick+0x80` + 1, `trick_sequence_end` with the stall, the sequence reset, `+0x30` 0; the meter gains what it returns) and physics mode 1: leaving mode 5 gives the rider the launch velocity (*The launch* above; an earlier reading had it drop at rest). Before the anim's marker 1, in the air with a landing predicted, the anim's rate is set so it ends at the landing (0.5–2). After it, `rider_catch_rail`, or on the snow anim 0x3D (the soft landing) and the riding state. At the anim's end: in the air the air idle (0x11F) and the fall (state 4), on the snow 0x3D and riding. The state never runs the air state's touchdown: no landing crash.

**The AI never plants** (read 2026-10-09): no AI controller sets the `Handplant` bit (13) of the riding, air or fall word. `ai_make_input` clears the words each tick; `ai_ride` (`0x10A960`) writes `ResetPath` and the attacks and calls the strategy (none writes bit 13: no `0x2000` in the AI's code, `0x100000`–`0x10E600`, but `ai_crouch`'s `JumpHeld`, the crouch's bit 13); `ai_air` (`0x10B250`) and `ai_fall` (`0x10B590`) leave it clear.

**The camera**: the chase controller brings in SPOKE when the arc starts (physics mode 5) and the chosen camera back once the rider is faster than 35 km/h ([camera.md](camera.md)).

**Scoring** (`trick_tick`, the milestones `0x459B08`): `trick+0x78` counts the time from the plant to the end, 500 points a second, with 2,000 more at each second from 2 to 12 s. **The name** (`trick_descriptor`): the stall's kind in word 1 bits 18–19, spelled from `0x43CED0` ("Handplant", "Handspring") after the Uber grind's word and before the press's, so a jump into it reads "BS 360 Handplant".

## The port

The [blend and release audit](stall-blends-audit.md) (2026-10-10) ports the exact entry rate, lean/animation-lean and pitch smoothing through the arc and plant, and the root fold before release clears lean, pitch and tilt. Animation lean and handplant balance remain intact. The arc's physics still precedes state input in the port; that phase-order difference remains registered.

`stall::find` and `Stall` transcribe the search (with the spot's flag), the arc (its first step in the tick the stall starts: `rider_jump_to_target` sets mode 5 in the state step, before the physics), the reach anim's rate, the phases, the balance and the launch off the spot (`Stall::launch`); `Board::step` starts one with `Input::plant` and runs it; `Tricks` scores the plant, the time and the milestones and names the sequence at the end. The anims' time is summed as the EE sums it. The rider's frame is the board's heading and normal rather than a quaternion: the arc turns both by the quaternion's axis and rate, and `Stall::play` turns the heading half a turn about the normal as `stall_play_anim` premultiplies the rotation by the pure quaternion of its up; the anims playing then turn by π about their roots (`anim_turn_roots(gp−0x7548 = π)`, before `anim_play_id`; the controller's own root untouched, so the new anim starts unturned), done in `anim::pick` as the turning anim is started.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x107578` | `rider_jump_to_target` | read | Above. |
| `0x334148` | `world_spline_nearest` | read | `(radius, near set, point, hit out, mask)`: the nearest spline point in the box ± the radius about the point, over the near set's third list (`+0x210`, `+0x214`; re-read 2026-10-09): by the entry's kind (`+0x08`) 2 a RailModifier's (`0x35C160`), 3 a flex rail's (`0x347D58`), 1 a spline segment whose spline's flags (`[+0x68]+0x1C`) meet the mask (`spline_segment_nearest`); others passed over. The riders' rail and stall searches hand it `Rider+0x860`, so they find only what their near set holds (ported: `Rails::nearest` with the near set, a RailModifier's entry by `NearSet::has_railmod`). |
| `0x138BA0` | `phys_arc_setup` | read | Mode 5's set-up. |
| `0x1391A8` | `phys_arc_step` | read | Mode 5's step. |
| `0x1329B0` | `state_stall_setup` | read | The state's fields: `+0x00` T/2 (the reach anim's rate, then the time), `+0x08` fast, `+0x0C` the spot's rail flag (the hit's spline `+0x58`, `+0x1C` & 1), `+0x10` facing back (the arc's `+0x94`). |
| `0x132A30` | `state_stall_input` | read | State 0xB. |
| `0x132FB8` | `stall_play_anim` | read | The table at `0x459BC8`. |
| `0x119BF0`, `0x119C38` | `trick_stall_start`, `trick_stall_end` | read | Above. |
| `0x104660` | `anim_kind_handplant` | read | Update kind 9. |
| `0x138B48` | `arc_enter` | read | Mode 5's entry: the velocity (spot − root) / (T/2); returns T/2. |
| `0x139548` | `arc_launch` | read | The launch velocity by the stall's phase, if still zero (*The launch*); 1 when it gives one. |
| `0x139178` | `arc_leave` | read | Mode 5's leave: `arc_launch`, then the rider's velocity = the launch velocity. |
| `0x139528` | — | read | Mode 5's post-step: `rider_bounds`. |
| `0x1328B0` | `state_stall_enter` | read | State 0xB's entry: the lean and the anim lean aim at 0 at 0.050000004 a tick (gp−0x756C, bits 0x3D4CCCCE), phase 1, a sound (`0x29D970`), the reach anim played at the rate that makes it last the arc (its length / T/2), `+0x04` 0, layers 1 and 0 faded out over 0.33 s (gp−0x7568; layer 1 ported: the race stops it as the stall starts). |
| `0x132F98` | — | read | State 0xB's leave: phase `+0x32C` 0, the balance `+0x244` aims at 0 at 0.05 a tick. |
