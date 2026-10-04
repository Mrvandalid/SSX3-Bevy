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
| +0x1F0 | lean input b: 45° per unit about the root's Y (forward) axis; −1 turning left in the snapshots, 0.36 turning right |
| +0x208 | lean input a: 30° per unit about X (side) |
| +0x214 | dead zone for both: 2·|+0x214| is subtracted from |a| and |b| |
| +0x250 | another rotation about X, 45° per unit |
| +0x2BC | board ground-alignment weight (1.0 riding and crouching, 0.7 in the air, 0.25 or 0 just after landing in the snapshots) |
| +0x2C8 | root shift along the root's Z, cm (3.5 crouching, 0 otherwise in the snapshots) |
| +0x318 | leg IK weight (1.0 in every snapshot) |
| +0x31C | board raise along +0x370, cm × +0x2BC, only if positive (0.35–0.62) |
| +0x320 | flag: the controller's root rotation is 180° about Z (`0x11D660`); presumably goofy stance |
| +0x370 | the ground normal (from the ray cast in `0x11D660`) |
| +0x390 | the normal the board aligns to (close to +0x370) |
| +0x3B0 | a vector the root moves along by 45 × model scale × +0x1F0 (`rider_lean`) |
| +0x280 | a signed value compared with ±0.5 when choosing anims (`0x131428`): likely the lean |
| +0x364 | the style mask for anim variants: one bit per character (set in setup from the character index: 0→1, 1→4, 2→0x20, 3→2, 4→8, 5→0x100, 6→0x200, 7→0x80, 8→0x10, 9→0x40) |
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
| +0xAA0 | the `RiderSphereTree` (collision spheres on 10 bones, radius scale 92 × the rider's size) |
| +0xAA8 | the IK object (set up by `0x374820`) |

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x11C298` | `rider_setup` | read | Setup state machine, one step per call (`Rider+0x880`): 0 allocates the AirPredictor and the model; 1 builds the load list of part files; 2 streams them in (up to 10 at a time); 3 attaches parts to the model; 5 and 4 finish and free the list; **6** hides some part slots (5, 6, 8, 9, 11), creates the controller (vtable `0x458058`), looks up the bones above by name (`0x310970`, `0x310A10` for masks), sets the style mask, scales the model by the character's size (`0x30D8C8`), **sets up the IK on head, hands, feet and hips** (`0x374820`), plays anim 5 (riding) once to pose the model and record bind offsets, plays it again, builds the sphere tree, and goes to state 7 (`0x11D390`). |
| `0x11D660` | `rider_place` | read | Puts the rider at a position and direction: casts a ray down to the ground (`0x32DBC8`, `0x336318`), sets the root (+0x110, +0x120: a rotation about Z from the direction), clears the riding state (+0x1F0…+0x35C), sets the controller's root rotation (180° about Z if +0x320), plays an anim and poses once. |
| `0x11EB60` | — | read | `0x3120E8(controller, Rider+0xB1C)` then `0x3121B8(controller)`: advances the controller's time (and calls `anim_update`). |
| `0x11EB98` | `rider_pose` | read | **The pose, every frame.** (1) Root = (+0x110, +0x120), adjusted by `rider_lean`; if state 5, `0x134DD0`. (2) If state ≠ 0xD and +0x2C8 ≠ 0: root position += root rotation ⊗ (0, 0, +0x2C8). (3) If +0x150: both board bones' locals reset to rest (translation 0, rotation identity), root rotation from +0x130/+0x140. (4) Forward kinematics from the root (`0x30FF28`). (5) If +0x2BC ≠ 0: the **board's ground alignment**. X = `board_rootg`'s world X axis, n = +0x390, θ = the angle between them (through asin of |n × X|); rotate `board_rootg` about n × X by +0x2BC·(90° − θ), so at weight 1 the board's long axis lies in the ground plane. If +0x31C > 0, move `board_rootg` along +0x370 by +0x31C·+0x2BC. Recompute `board_childg`'s world transform from its local. (6) If state ≠ 0xD and +0x318 ≠ 0: **leg IK** (`rider_leg_ik`) for each leg, to `board_childg`'s world transform combined with the setup offsets. (7) Write the world matrix (+0x160…). |
| `0x11FA10` | `rider_lean` | read | The root's lean. a = sign(+0x208)·max(0, |+0x208| − 2|+0x214|), b likewise from +0x1F0. If either is non-zero: root position += root rotation ⊗ p (p = `board_rootg`'s local translation × model scale), rotate the root by a·30° about X then b·45° about Y (both applied on the right, in the root's own frame), and move back by root rotation ⊗ (−p). So the rider tilts about the board's root bone. Then if +0x250 ≠ 0, rotate by +0x250·45° about X. Finally root position += +0x3B0 · (model scale × +0x1F0 × 45). |
| `0x11F3D8` | `rider_leg_ik` | read | Two-bone leg IK on world transforms, `(weight, rider, [thigh, shin, foot], target)`. Foot = target (position and rotation; at weight < 1 moved part way, rotation through `0x31B778`). l₁ = the shin's local X translation × model scale, l₂ = the foot's. c = (d² − l₁² − l₂²)/(2 l₁ l₂), d = |foot − thigh|, clamped to ±1. Shin rotation = thigh rotation · rotZ(asin(c) − 90°) (that is −acos(c) about the thigh's local Z). Knee = thigh position + thigh rotation ⊗ (l₁, 0, 0); the foot this gives = knee + shin rotation ⊗ (l₂, 0, 0). The thigh is swung by the smallest rotation taking that foot's direction from the hip onto the target's (axis = a × b of the unit directions, angle asin|a × b|, skipped below 1e−5), applied on the left. Then shin rotation and position are recomputed. So the knee bends in the plane the animated thigh defines. |
| `0x31BBF0` | — | read (by use) | asin. `0x31B918` gives sin and cos of an angle (used with half angles to build quaternions). |
| `0x310970` | — | skim | A bone's index by name in a part (`model, part, name`). |
| `0x310A10` | — | skim | A bone mask (u64) from a comma-separated list of names. |
| `0x374820` | — | to read | IK setup: `(ik, head, handleft, handright, footleft, footright, hips)`. |
| `0x3754D0` | — | to read | Called in setup state 5 on the IK object. |
