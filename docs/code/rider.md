# The rider object

The object behind each rider (player and AI); the physics record (`docs/tuning/board.md` §3) is part of it. Fields are offsets from the object's start.

## Fields

| Field | Meaning |
|---|---|
| +0x110 | position (vec4): the model's root; equal to the physics position (+0x1D0) |
| +0x120 | rotation (quaternion): the model's root; its axes are exactly the physics frame, model X = side (+0x1A0), Y = forward (+0x1B0), Z = up (+0x1C0) |
| +0x130, +0x140 | an alternative position and rotation used when +0x150 is set |
| +0x150 | flag: board bones reset to rest, root from +0x130/+0x140 |
| +0x160…+0x19F | the rider's world matrix, written at the end of `rider_pose` |
| +0x1A0, +0x1B0, +0x1C0, +0x1D0, +0x1E0 | the physics record: side, forward, up, position, velocity (`docs/tuning/board.md` §3) |
| +0x1F0…+0x2D3 | **smoothed values**, 19 of them, 12 bytes each: (value, rate, target). Every step `rider_smooth_values` moves each value toward its target by at most its rate. The ones known: |
| +0x1F0 | the **lean**, −1 hard left to 1 hard right: aimed at the stick by `rider_aim_lean`; tilts the rider 45° per unit about the root's Y (forward) axis (`rider_lean`) |
| +0x1FC | the **animation lean**: aimed at +0x1F0 at 1/30 per step while riding (`state_ride_input`); the blend value of the riding anims (`docs/code/anim.md`, *Update kinds*) |
| +0x208 | lean a: 30° per unit about X (side) (`rider_lean`) |
| +0x214 | the **brake** (the stick pulled back), aimed by `rider_aim_crouch`, its sign following the lean's side: friction ∝ speed (`ground_friction`), a stop on gentle ground, no boost thrust; with it non-zero the riding state plays ids 0xB–0xD; `rider_lean` subtracts 2·|+0x214| from |a| and |b| |
| +0x220 | the **crouch** (tuck): aimed by `rider_aim_crouch`; riding plays ids 6–8 instead of 5 when it exceeds (1 − |lean|)/2 |
| +0x250 | another rotation about X, 45° per unit |
| +0x2BC | board ground-alignment weight (1.0 riding and crouching, 0.7 in the air, 0.25 or 0 just after landing in the snapshots) |
| +0x2C8 | root shift along the root's Z, cm (3.5 crouching, 0 otherwise in the snapshots) |
| +0x318 | leg IK weight (1.0 in every snapshot) |
| +0x31C | board raise along +0x370, cm × +0x2BC, only if positive (0.35–0.62) |
| +0x320 | the stance flag: set, the controller's root is turned 180° about Z and its clips play mirrored (`rider_place`, `rider_switch_stance`); the carve and brake blends and the air anims read their side through it. Set at setup to +0x324, toggled by riding switch ([tricks.md](tricks.md)) |
| +0x324 | the rider's own stance, 1 goofy: the character's profile flag (`0x14EF70`, the int at `0x5303B4` + character × 0x88, set in `rider_setup` state 7, `0x11D390`). Moby, Allegra, Elise and Psymon are goofy |
| +0x370 | the ground normal (from the ray cast in `0x11D660`) |
| +0x390 | the normal the board aligns to (close to +0x370) |
| +0x3B0 | a vector the root moves along by 45 × model scale × +0x1F0 (`rider_lean`) |
| +0x280 | a signed value compared with ±0.5 when choosing anims (`0x131428`): likely the lean |
| +0x364 | the style mask for anim variants: one bit per character (set in setup from the character index: 0→1, 1→4, 2→0x20, 3→2, 4→8, 5→0x100, 6→0x200, 7→0x80, 8→0x10, 9→0x40) |
| +0x438 | a sub-state; in 2, 3 or 0xD the lean's rate is × 0.756 (`rider_aim_lean`) |
| +0x77C | the state machine: the current state at +0xDE4 (`rider_set_state`) |
| +0x780 | the model (`RiderModel`, built by `0x30D1E0`) |
| +0x784 | the animation controller (`RiderAnim`) |
| +0x788 | the `AirPredictor` (`0x113138`) |
| +0x86C | the character index |
| +0x880 | setup state (0–7, see `0x11C298`) |
| +0x894 | the load list during setup |
| +0x89C | bone index: hips |
| +0x8A0, +0x8A4 | bone indices: `board_rootg`, `board_childg` (part file 1) |
| +0x8A8 | head |
| +0x8AC | middlespine |
| +0x8B0, +0x8B4 | handleft, forearmleft |
| +0x8B8, +0x8BC | handright, forearmright |
| +0x8C0 | bone mask: lowerspine and up, both arms (plus the `morph` bones of part 7) |
| +0x8C8 | bone mask: upperspine and up, both arms (plus `morph`) |
| +0x8D0 | bone mask: neck, head, clavicles |
| +0x8E0, +0x8E4, +0x8E8 | thighright, shinright, footright |
| +0x910, +0x914, +0x918 | thighleft, shinleft, footleft |
| +0x8F0, +0x900 | from setup: footright's position and rotation in `board_childg`'s frame, from anim 5 (riding, clip 35) at time 0: the leg IK target |
| +0x920, +0x930 | the same for footleft |
| +0x940, +0x970, +0x9A0 | flags from the model's part list (which accessory slots are filled) |
| +0x950…+0x9CC | negated bind translations of the head, middlespine and hips, at two moments of setup |
| +0xAA0 | the `RiderSphereTree` (`rider_setup` state 6, `0x3293D8`/`0x329490`): ten collision spheres on the posed bones, by name: `lowerspine` 25 cm, `head` 20, `bicepleft`, `forearmleft`, `bicepright`, `forearmright` 15 each, `thighleft` 25, `shinleft` 20, `thighright` 25, `shinright` 20; the tree's bound 92 × the rider's size. The port has one sphere (35 cm, 90 cm up): its physics has no pose |
| +0xAA8 | the IK object (set up by `0x374820`) |

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x11C298` | `rider_setup` | read | Setup state machine, one step per call (`Rider+0x880`): 0 allocates the AirPredictor and the model; 1 builds the load list of part files; 2 streams them in (up to 10 at a time); 3 attaches parts to the model; 5 and 4 finish and free the list; **6** hides some part slots (5, 6, 8, 9, 11), creates the controller (vtable `0x458058`), looks up the bones above by name (`0x310970`, `0x310A10` for masks), sets the style mask, scales the model by the character's size (`0x30D8C8`), **sets up the IK on head, hands, feet and hips** (`0x374820`), plays anim 5 (riding) once to pose the model and record bind offsets, plays it again, builds the sphere tree, and goes to state 7 (`0x11D390`). |
| `0x11D660` | `rider_place` | read | `(height, rider, position, direction, anim)`: with height ≥ 0, a segment query from 70 m below the position to 2 m above it (`0x32DBC8`, `0x336318`) finds the ground, and the rider goes `height` above it, its up turned onto the ground normal; the root's rotation about Z from the direction (atan2); the frame synced, the normal `+0x370`, the riding state cleared (+0x1F0…+0x35C), the controller's root rotation (180° about Z if +0x320); the anim played and posed once; and for the human players the chase controller reset (`0x15CD60`, [camera.md](camera.md)). |
| `0x11EB60` | — | read | `0x3120E8(controller, Rider+0xB1C)` then `0x3121B8(controller)`: advances the controller's time (and calls `anim_update`). |
| `0x11EB98` | `rider_pose` | read | **The pose, every frame.** (1) Root = (+0x110, +0x120), adjusted by `rider_lean`; if state 5, `0x134DD0`. (2) If state ≠ 0xD and +0x2C8 ≠ 0: root position += root rotation ⊗ (0, 0, +0x2C8). (3) If +0x150: both board bones' locals reset to rest (translation 0, rotation identity), root rotation from +0x130/+0x140. (4) Forward kinematics from the root (`0x30FF28`). (5) If +0x2BC ≠ 0: the **board's ground alignment**. X = `board_rootg`'s world X axis, n = +0x390, θ = the angle between them (through asin of |n × X|); rotate `board_rootg` about n × X by +0x2BC·(90° − θ), so at weight 1 the board's long axis lies in the ground plane. If +0x31C > 0, move `board_rootg` along +0x370 by +0x31C·+0x2BC. Recompute `board_childg`'s world transform from its local. (6) If state ≠ 0xD and +0x318 ≠ 0: **leg IK** (`rider_leg_ik`) for each leg, to `board_childg`'s world transform combined with the setup offsets. (7) Write the world matrix (+0x160…). |
| `0x11FA10` | `rider_lean` | read | The root's lean. a = sign(+0x208)·max(0, |+0x208| − 2|+0x214|), b likewise from +0x1F0. If either is non-zero: root position += root rotation ⊗ p (p = `board_rootg`'s local translation × model scale), rotate the root by a·30° about X then b·45° about Y (both applied on the right, in the root's own frame), and move back by root rotation ⊗ (−p). So the rider tilts about the board's root bone. Then if +0x250 ≠ 0, rotate by +0x250·45° about X. Finally root position += +0x3B0 · (model scale × +0x1F0 × 45). |
| `0x11F3D8` | `rider_leg_ik` | read | Two-bone leg IK on world transforms, `(weight, rider, [thigh, shin, foot], target)`. Foot = target (position and rotation; at weight < 1 moved part way, rotation through `0x31B778`). l₁ = the shin's local X translation × model scale, l₂ = the foot's. c = (d² − l₁² − l₂²)/(2 l₁ l₂), d = |foot − thigh|, clamped to ±1. Shin rotation = thigh rotation · rotZ(asin(c) − 90°) (that is −acos(c) about the thigh's local Z). Knee = thigh position + thigh rotation ⊗ (l₁, 0, 0); the foot this gives = knee + shin rotation ⊗ (l₂, 0, 0). The thigh is swung by the smallest rotation taking that foot's direction from the hip onto the target's (axis = a × b of the unit directions, angle asin|a × b|, skipped below 1e−5), applied on the left. Then shin rotation and position are recomputed. So the knee bends in the plane the animated thigh defines. |
| `0x111538` | `rider_set_state` | read | `(machine, state)`: leaves the current state (`0x111578`), stores the new one at `+0xDE4` and enters it (`rider_state_enter`). |
| `0x111630` | `rider_state_enter` | read | Calls the new state's entry function with its state object (at `machine + offset`): 0 riding `0x131608` (+0x1C0), 1 `0x12FC60`, 2 crouch `0x12E980`, 4 `0x12F620`, 5 air `0x133128`, 6 `0x12BE20`, 7 `0x131D08`, 8 `0x12CA30`, 9 `0x12F230`, 10 `0x12C5C8`, 0xB `0x1328B0`, 0xC `0x136268`. The snapshots show 0 riding, 2 charging an ollie, 4 just after landing, 5 in the air. |
| `0x131620` | `state_ride_input` | read | **The riding state's input step.** Stick values are 6-bit signed fields of the pad word, /31. The lean's target is the stick, held within ±0.5 while a jump charges; then `rider_aim_lean`, and `rider_aim_crouch` with the tuck. Then the anim: with +0x214 zero, +0x1FC is aimed at +0x1F0 at 1/30 per step, and the id is 5 (riding), or 8, 7 or 6 when the crouch +0x220 exceeds (1 − |lean|)/2 (8 if +0x2FC > 0; else 7, or 6 from 1,666.7 cm/s outside sub-states 2–3). Below 833.3 cm/s it plays 0x16 (with the tuck, or with |lean| > 0.2). If |+0x1FC| > 0.6 and |+0x3B8| > 0.7 (the board's side steep: carving hard across a steep slope) it plays, on a coin toss each tick, the flourish 0x10 or 0x11 (clips 70/71, 21 frames; by the lean's side, negated with the stance flag), which plays out while category 5 stands (the anim lean then follows the lean), then returns to riding by its end behaviour (4). With +0x214 non-zero: +0x1FC aimed at 0, ids 0xB–0xD. During landings (category 10) +0x1FC is aimed at 0. |
| `0x113E80` | `rider_aim_lean` | read | `(lean, rider)`: below 694.54 cm/s the lean is scaled by speed / 694.54. Target +0x1F8 = lean; rate +0x1F4 = clamp(12.0024 × |lean − +0x1F0|, 0.1, 14.0012) / 60, × 0.756 in sub-states 2, 3 and 0xD. Called every step, so the lean closes about a fifth of the gap per step. |
| `0x113F88` | `rider_aim_crouch` | read | `(crouch, brake, rider)`: crouching cancels the brake (aimed at 0, 0.0417 a step) and braking the crouch (0.1 a step). Otherwise the crouch +0x220 aims at its input at 10% of the gap a step (0.01 within 0.1 of it), and the brake +0x214 at its input (none while crouched or riding backwards), negated when the lean is to the left and the brake not yet established, at clamp(gap, 0.1, 1) × 0.0417 a step. |
| `0x1211F8` | `rider_smooth_values` | read | Calls `rider_cloth_flap`, then moves each of the 19 smoothed values (+0x1F0 … +0x2C8) toward its target by at most its rate, landing on it when within reach. |
| `0x120378` | `rider_cloth_flap` | read | Clothes and hair: sets the playback rate of layers 3–5 from the rider's speed through the air, clamp(speed / constant, 0.5, 2); for the rider whose turn it is (frame count mod 6), picks the layer 3/4/5 flap anims (ids 0x19B–0x1AF) by the wind direction in the head's, middlespine's and hips' frames. |
| `0x1234D0` | `rider_respawn_at` | read | Puts a rider at a transform: physics mode 3, state 0xD, `rider_place`, then state 6 (its object's +0x290 = 2). |
| `0x1235F8` | — | read | State 9 (its object's +0x350 = 1), physics mode 3 (from script code at `0x30B3E8`). |
| `0x12F230`, `0x12F398` | `state_reset_enter`, `state_reset` | read | **State 9, the reset to the path** (from `rider_reset_to_path`). Its object (`machine+0x350`): `+0x00` the kind wasn't 0, `+0x04` the progress, `+0x08` the rider. Entry: progress 0, anim layer 2's weight 0; for a human player (`0x12F588`) a viewport fade (`0x2E4098`: 0.5 s out, 0 held, 0.5 s in, with two full-screen effects in (1, 1, 1), the first component scaled by the fade, `0x2EB838`). Each tick (physics mode 3, frozen) the progress moves to 1 by 0.025 × `Rider+0x300` (in f32, past 0.5 on the 20th tick, 1 on the 41st). Crossing 0.5: the rider's path tracking (`rider_path_update`, `0x112D58`), then `rider_place` with 200 cm (1,000 when `0x14DD58(…, 0)` and the byte `0x535612` is 2; 0 in the race snapshots) at its point on its path (`+0x490`) facing the path's segment direction at its distance (`0x26A5E0` on `+0x4C4`); `0x11DF18(rider, 1)`: anim layer 2's weight 0, the velocity the forward × 833.3 cm/s made level, the machine reset (`0x111890`) and the current camera controller reset at the position; then the meter (`0x119368`: the sequence's points banked into the score, `0x11A7A8`, with their messages; the sequence and the combo reset; the reset count `trick+0x120` + 1; it returns the meter × −0.1 when the kind wasn't 0, × −0.7 when it was, added by `rider_meter_add`). At 1: the fade released, `trick_takeoff_end(trick, 0, 0)`, layer 2's weight 1, the fall state (4) and physics mode 1. |
| `0x112D58` | `rider_path_update` | read | The rider's path: up to six paths near the root (`0x26ACC0` on the path manager `0x4D2DA0`), each projected (`0x26A150`); with the rider on the ground or within 200 cm of the path's end, the one nearest the root and the point 796 cm ahead on it wins; then the distance along it (`+0x4C4`, `0x26A360`), its point (`+0x490`) and the point 796 cm on (`+0x4A0`). |
| `0x26A5E0` | — | read | A path's segment record at a distance: the segments (16 bytes: a direction and a length) walked until the distance falls within one; its direction. |
| `0x12A560` | `riders_place_on_path` | read | Puts riders (all, or one) 10 m back along a path from the path manager, in state 0 and physics mode 0: a debug or race-control helper. |
| `0x123640` | `rider_reset_for_run` | read | At a run's start: plays anim 5, places the rider at the start, clears the smoothed values. |
| `0x12E9B8` | `state_crouch_input` | read | The ollie-charging state's input: the lean's target is the stick within ±0.5; on release, the jump. Also aims +0x2AC and +0x2B8 at −1/0/1 from two more stick fields. |
| `0x116378` | `rider_check_finished` | read | From the riding, crouch and press states: with the finish time `+0x470` set (≥ 0, by the race at the line) the finish state (10); returns 1. |
| `0x12C5C8`, `0x12C678` | `state_finish_enter`, `state_finish` | read | **State 10, the finish.** Its object (`machine+0x360`): `+0x00` the phase. Entry: `0x119368(trick, 1)` (the sequence banked, the combo ended; its meter share unused); phase 1 if already at most 277.8 cm/s with no ground spin on ground flatter than 0.8 (`+0x378`), else 0. Each tick the anim lean (`+0x1FC`) follows the lean at 1/30. **0**: anim 0x15 (clip 63) while it plays or, with no ground spin, when riding backwards turns the rider round (`rider_switch_if_backwards`), the crouch and brake let go; else on the ground: anim 0xB (braking), the lean aimed at 0.1 its own way (−0.1 with none), no boost, no ground spin; on ground flatter than 0.8 the velocity keeps 0.97 a tick and `rider_aim_crouch(0, 1)` brakes until the brake is full or the speed under 277.8 cm/s, then phase 1; steeper, crouch and brake let go. **1**: crouch, brake and lean let go, the velocity keeps 0.93 a tick; once the brake is under 0.2 and the lean 0: phase 2, anim 4 (clip 31) and a reaction (`0x10E028`: kind 1 if `+0x100` is set (through to the next heat), else 4). **2**: still; the reactions run at 0.75 (`rider_reaction`); when layer 1 has none left, `+0x470` at least 10 and phase 3. **3**: still. |
| `0x12F620`, `0x12F730` | —, `state_fall` | read | **State 4, the fall** (off the ground without a jump). Entry: the start's "magnitude" max(|lean|, crouch) and its direction atan2(crouch, lean), the grab capture pending, the attacks flag set, the prewind easing to 0 (rate 1/30). Each step: `ResetPath`; punches and blocks while the attack buttons stay held from the start (`rider_attack`); `Handplant` → `rider_jump_to_target` (the crouch target 1); `rider_catch_rail`; no boost. The lean's target is the stick and the crouch's the stick forward, both at 0.05 a tick (the anim lean follows the lean, the brake aims at 0), but only while the grab combination held at the start (pad byte 2) stays held and the stick stays within 90° of the start's direction with at least half its size; otherwise both aim at 0. With no grab held at the start, the targets are 0 from the first step. Anim 9 (clips 55/54/56 by the anim lean, update kind 3), or 10 (55/53/56) when the crouch exceeds (1 − |lean|)/2, unless a category-9 anim plays. When the lean, crouch and brake are all 0 (and no grab capture): anim 0x11F (unless playing or a category-9 one plays) and the air state (5). |
| `0x132A30` | `state_stall_input` | read | State 0xB, the stall ([stalls.md](stalls.md)); on its way off the spot it applies `rider_lean` to the root (+0x110) and zeroes the lean (+0x1F0, its rate and target). |
| `0x115168` | — | skim | Negates the lean and its neighbours (+0x1F0 … +0x21C, +0x280): switching stance. |
| `0x31BBF0` | — | read (by use) | asin. `0x31B918` gives sin and cos of an angle (used with half angles to build quaternions). |
| `0x310970` | — | skim | A bone's index by name in a part (`model, part, name`). |
| `0x310A10` | — | skim | A bone mask (u64) from a comma-separated list of names. |
| `0x374820` | — | to read | IK setup: `(ik, head, handleft, handright, footleft, footright, hips)`. |
| `0x3754D0` | — | to read | Called in setup state 5 on the IK object. |
