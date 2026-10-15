# The camera, second pass: the free and script cameras, the triggers' housekeeping, the bounds

The functions in `0x15C9A0`–`0x1797C8` that [camera.md](camera.md) left skimmed (round of 2026-10-12): 112, every one read as PLAN.md §4 asks (decompiled or disassembled, gp words and constants resolved with `elf-words`, callers and vtable slots found with `code-calls`/`code-refs`). camera.md stays the reference for the chase camera, the controller and the trigger test; this doc adds what each remaining function does. None of them runs in a race outside the cinematics, the replays and the debug cameras, except the octree walk (`cam_octree_collect_partial`), which every human player's trigger test goes through.

The global vectors these functions use: `0x4FEBA0` the identity matrix; `0x4FEB40`, `0x4FEB50`, `0x4FEB60` the X, Y and Z axes (the rotation helpers turn about them); `0x4FEB30` and `0x4FEAD8` the vectors a new free camera's and a new volume's place start from (bss, written outside this area).

## The view and the camera object

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x15D7F0` | `cam_view_up_yaw` | read | No caller or pointer. The yaw of the view quaternion's (`+0x30`–`+0x3C`) rotated Y axis: x = 2(qx qy − qw qz), y = 1 − 2(qx² + qz²); `math_atan(y / x)`, with x = 0 giving 0 (y = 0), +π/2 (y > 0) or −π/2, and x < 0 adding π (y > 0) or subtracting it (gp−0x6CC0…−0x6CB4). |
| `0x15D8F0` | `cam_view_pitch` | read | No caller or pointer. The same axis's z, 2(qy qz + qw qx), over the axis's length (VU0), through `math_asin`: its elevation. |
| `0x15DB50` | `cam_reset_players_chase` | read | No caller or pointer. The race context's (`[gp−0x848] + 0x84`) camera list (`+0x84`): player 1's chase controller (`+0xA8`) reset (its slot `+0x20`, `cam_ctrl_reset`); with two or more cameras, player 2's too. |
| `0x15DDF8` | `cam_object_delete` | read | The camera object's deleting destructor (its vtable `0x45B4A8` sits at `+0x90`: the object derives from the view): the three controllers' lists emptied (`cam_ctrl_clear`), the three deleted through their slot `+0x08` (flags 3), the embedded chase object at `+0xC0` destroyed (`0x176E18`, DEFAULT_3's delete, flags 2: not freed), the view's vtable `0x45B4D0` back, freed on flag bit 0. |
| `0x1680A0` | `cam_view_delete` | read | The view's deleting destructor: vtable `0x45B4D0` at `+0x90`, freed on bit 0. |

## The controllers' destructors

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x15CC80` | `cam_ctrl_base_delete` | read | The controller base: vtable `0x45B558` at `+0x14`, its algorithm list deleted (`cam_list_delete` with flags 3), freed on bit 0. |
| `0x15CE80` | `cam_manual_ctrl_delete` | read | The manual controller: vtable `0x45B4F8`, its two free cameras (`+0x18`, `+0x1C`) deleted through their slot `+0x08` (flags 3), then the base's. |
| `0x161A80` | `cam_ctrl_delete` | read | The chase controller: vtable `0x45B528`, its buffer `+0x20` freed (`mem_free`), then the base's. |
| `0x169140` | `cam_script_ctrl_delete` | read | The script controller: vtable `0x45C048`; for both `ScriptObjCam` slots of its array `+0x1C`, the object unregistered (`scriptobj_unregister`, `0x283000`) and deleted through its slot `+0x08` (flags 3); the array freed (`mem_free_array`), then the base's. |

## The debug free cameras

Two algorithms the manual controller holds ("Manual Cam Algo", id 0x51; "Editor Cam Algo", id 0x50); only the debug code selects them (camera.md).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x15F9A8` | `cam_free_base_new` | read | The root class's fields (vtable `0x45BA00`; fov π/4 from `0x167EA0`, near 10, far 30,000 (gp−0x6C48); id 0x4E), then the free class: vtable `0x45B998`, id 0x4F, the eye `+0x20` the vector at `0x4FEB30`, the pitch `+0x30` and yaw `+0x34` 0. |
| `0x15FA28` | `cam_free_eye_quat` | read | Slot `+0x10`: the identity moved to the eye (`+0x20`), turned by −pitch (`+0x30`) about Y and the yaw (`+0x34`) about Z (each an axis-angle matrix from `math_sincos`, applied by VU0 in that order), made a quaternion (`0x31B210`) into the caller's buffer. |
| `0x15FD78` | `cam_free_manual_new` | read | `cam_free_base_new`, then id 0x51 and vtable `0x45B930`. |
| `0x15FDB8` | — | read | An empty slot of the free classes. |
| `0x15FDC0` | `cam_free_fly` | read | The free cameras' compute. Player 1's camera (`[[gp−0x848]+0x84]+0x84`, its first entry)'s manual controller's input map (`+0xA4` → `+0x0C`) read for codes 0x34 (s, a speed), 0x31 (pitch), 0x30 (turn), 0x32 (move), 0x33 (strafe) (`input_value`). k = max(s, 2) (the decompile's select is that); the pitch += k × pitch input × 0.62831855 / 60, held to ±π/2 (gp−0x6C34, −0x6C30); the yaw += k × turn input × 0.62831855 / 60, wrapped to [0, 2π) (× 0.15915494, floor, × 2π). The eye += (cos p cos y, cos p sin y, sin p) × s × move × 25, then += (sin y, −cos y, 0) × s × strafe × −25 (the raw s, not k). |
| `0x160020` | `cam_free_editor_new` | read | `cam_free_base_new`, then id 0x50 and vtable `0x45B8C8`. |

## The script cameras' jitter (roll) and the kinds

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1601A0` | `cam_jitter_step_roll` | read | `(strength f12, jitter)`: the strength to `+0x1C`. Strength 0: the old target `+0x08`, the time `+0x24` and the new target `+0x14` all 0. Else when the time is past the period (`+0x2C`, strictly): the old target = the new, then new targets drawn (`rand_clock`, its low 23 bits as a float's mantissa in [1, 2), mapped to (m − 1 − 0.5) × 2, so [−1, 1)) **until one differs from the old by at least 0.5**, the time 0; otherwise the time += 1/60 (gp−0x6C20). |
| `0x160460` | `cam_jitter_roll` | read | The roll offset: 0 with strength 0, else strength × (time / period × 0.007853982) × (new − old) (gp−0x6C1C): the sawtooth camera.md describes. |
| `0x169528`, `0x169D68`, `0x16A4C8`, `0x16ADA8` | `cam_scriptman_new`, `cam_scripttarget_new`, `cam_scriptsubject_new`, `cam_scriptalgo_new` | read | The four kinds' constructors: `cam_script_base_new`, the kind's vtable (`0x45C470`, `0x45C408`, `0x45C3A0`, `0x45C338`), the jitter set up (`cam_jitter_init`) at `+0x74` (manual, target) or `+0x70` (subject, algorithmic), the id (0x56, 0x57, 0x58, 0x59), the eye `+0x30` the vector at `0x4FEB30`, roll, yaw and pitch (`+0x40`–`+0x48`) 0. |
| `0x169588`, `0x169DC8`, `0x16A528` | — | read | Each kind's slot thunk that calls its own `+0x28` (the compute). |
| `0x1695B0`, `0x169DF0`, `0x16A550`, `0x16B1C0` | — | read | Each kind's thunk calling its own `+0x18` (the reset) with 0. |
| `0x169898`, `0x169FF8`, `0x16A8D8`, `0x16B828` | `cam_scriptman_eye_quat`, `cam_scripttarget_eye_quat`, `cam_scriptsubject_eye_quat`, `cam_scriptalgo_eye_quat` | read | Slot `+0x10`, the same code (byte for byte but the jitter's offset): the identity moved to the eye `+0x30` plus the jitter's offset (`cam_jitter_offset` with the yaw `+0x44` and pitch `+0x48`); turned about X by the roll `+0x40` plus `cam_jitter_roll`, about Y by −pitch, about Z by the yaw (each by the axis vector's rotation matrix, in that order); the quaternion of the result (`0x31B210`). |
| `0x16AE08` | `cam_scriptalgo_reset` | read | The algorithmic kind's reset (slot `+0x18`). Its data (`ScriptObjCam` `+0x14` → `+0x08`) through `scriptcam_algo_ext` (`0x27C3C8`: near `+0x00`, far `+0x04`, blend `+0x14`, step limit `+0x18`, the rider's role `+0x1D`, the fixed-angles flag `+0x1E`) and its curves (`scriptcam_algo_curves`, `0x27C420`) into `+0x4C`… (v0 ahead, v1 up, v2 distance, v3 pitch°, v4 yaw°, v5 roll°, v6 fov°, v7 and v8 the jitters). Near and far from the data; the fov v6 × 0.017453294; the roll v5° + the object's `+0x70`. The rider: `nis_cast_rider` by the role (gp−0x84C, the data's `+0x08`), else the riders' manager's first (`[[gp−0x848]+0x84]+0x0C` → `+0x28`). The look-at `+0x20` = its root (interface `+0x2C`) + forward (`+0x1B0`) × v0 × the model's `+0x144` + up (`+0x1C0`) × v1 × the model's `+0x140`. With the flag: pitch v3°, yaw v4°. Without: pitch = the forward's elevation (atan of z over the horizontal length, ±π/2 when that is 0) − v3°; yaw = v4° + the forward's heading (atan2 by quadrant). Pitch += the object's `+0x74`, yaw += its `+0x78`. The eye `+0x30` = look-at − (cos p cos y, cos p sin y, −sin p) × v2. Then the jitter's steps (`cam_jitter_step_xy` with v7, `cam_jitter_step_roll` with v8). |
| `0x16B1F0` | `cam_scriptalgo_compute` | read | The algorithmic kind's compute (slot `+0x28`): as the reset up to the target eye E′ (the planes, fov and roll first, the curves after the rider). The eye then moves toward it: E = h E′ + (1 − h) × the old eye, h the data's `+0x14`; if \|E − old\| × 59.999996 exceeds the data's `+0x18` (a speed per second), the eye = old + (E − old) normalised × `+0x18` / 60 (gp−0x6488, −0x6484); w 1. The yaw `+0x44` and pitch `+0x48` from look-at − eye (atan2 by quadrant; the pitch positive looking up), then the jitter's steps as the reset's. |

After `cam_scriptalgo_eye_quat`'s return, its range holds two helpers nothing calls: a float clamped to [5, 80] and one to [−3,000, 3,000] (gp−0x6480, −0x647C).

## The trigger manager's housekeeping

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x16BD50` | `angle_wrap_pi` | read | An angle (radians, in place) wrapped to [−π, π): x − 2π floor(x / 2π + 0.5) (gp−0x6478, −0x6474). |
| `0x16BDA0` | `angle_wrap_clamp_half_pi` | read | The same, then held to [−π/2, π/2]. |
| `0x16BE10`, `0x16BE58` | `angle_wrap_deg`, `angle_wrap_clamp_deg` | read | The same two on degrees (through radians, × 0.017453294 and × 57.295776). After them, in place, unreferenced clamps to [−180, 180], [0, 10], [0, 30] and [−10,000, 10,000]. None of the six has a caller. |
| `0x16BF58`, `0x16C640` | — | read | Constructors that clear a word (the block array's, an inside list's head). |
| `0x16BF68`, `0x16C618` | — | read | Deleting destructors of empty classes (the block array, a trigger): freed on bit 0. |
| `0x16BF90` | — | read | An array object's constructor: its word cleared, then `cam_trig_array_clear`. |
| `0x16BFB0` | `cam_trig_array_free` | read | Every trigger of a block array (`+0x00` the pointers, `+0x04` the count): its `+0x08` buffer freed, its two actions (`+0x0C`, `+0x10`) destroyed through their slot `+0x08` and freed, the trigger deleted (`0x16C618`, flags 3), the slot cleared; then `cam_trig_array_clear`. |
| `0x16C108` | `cam_trig_array_delete` | read | `cam_trig_array_free`, then the pointer array freed. Its range ends with an unreferenced find: the trigger whose first word is the id, else 0. |
| `0x16C1E0` | `cam_triggers_read_block` | read | Reads a trigger block from a file by name: 1 when the file doesn't exist (`0x317C60`); else the array freed, a "Read Buffer" of the file's size (`0x317CC0`) allocated 256-aligned, read (`0x3E1FC0`); 2 if the buffer is null, else the block parsed (`0x16C298`) and the buffer freed, returning the parser's result. |
| `0x16C400` | `cam_trig_array_clear` | read | `+0x04`, `+0x08`, `+0x10` 0, `+0x0C` 7. |
| `0x16C418`, `0x16C440` | — | read | Header readers: a u32 into `+0x0C`; three u32s into `+0x10`, `+0x04`, `+0x08` (0). The reading helper (`0x2D2280`) takes a little-endian word from a cursor byte by byte and advances it by 4. |
| `0x16C538`, `0x16C560` | — | read | Wrappers: a volume (`0x172E88`), a bound object (`0x171700`): 0, or 4 and 5 on failure. |
| `0x16C588` | `cam_trig_action_read` | read | An action: its header (`0x171320`; 6 on failure); type 1 (bound) its bound object at `+0x08` (`0x16C560`), type 2 (spline) its points (`0x171DC8`), others nothing. |
| `0x16C650`, `0x16C698` | — | read | An inside list's deleting destructor and its free: every node (next at `+0x04`) freed, the head cleared. |
| `0x16C7E8` | `slist_remove_free` | read | Removes a node from a singly linked list (head at `[a0]`, next `+0x04`), frees it and returns the node after it (0 if not found). |
| `0x16C870` | `cam_trigman_new` | read | The manager: the block array, the two players' inside lists (`+0x14`, `+0x18`), their stacks (`+0x1C`, `+0x3C`, `cam_trig_stack_clear` by `0x16D280`). |
| `0x16C8F8` | `cam_trigman_delete` | read | `cam_triggers_unload`, the inside lists freed (last first), the array's destructor (flags 2), freed on bit 0. |
| `0x16CE38` | `cam_triggers_load_file` | read | No caller or pointer: `cam_triggers_read_block`, and on success every trigger's `+0x20` cleared (out of the octree). |
| `0x16CF18` | — | read | A thunk to `cam_triggers_unlink`. |
| `0x16D280` | — | read | A stack's constructor: `cam_trig_stack_clear`. |

## The trigger readers

The entries' fields (camera.md, *Camera triggers*) as each reader fills them; every reader returns the bytes it read (4 a word, 12 a vector).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x171558` | `cam_action_bound_read` | read | Type 1 at `+0x00`; six floats `+0x0C`–`+0x20`; the flag word `+0x24`; the fixed look-at, a vector, `+0x28`. |
| `0x171610` | `cam_action_switch_read` | read | Type 0; the time `+0x0C`; the id `+0x08`. |
| `0x171668` | `cam_action_spline_read` | read | Type 2; five floats `+0x0C`–`+0x1C` (the spline camera's time, fov and look-at height among them, camera.md). |
| `0x171B80`, `0x171C70`, `0x171D80` | `cam_bound_box_read`, `cam_bound_line_read`, `cam_bound_point_read` | read | A bound object's type at `+0x28` (1, 2, 3), then through its own accessors: the position (slot `+0x08`, a vector), the scale (`+0x28`, a vector), the three rotations (`+0x10`, `+0x18`, `+0x20`: `+0x0C`, `+0x10`, `+0x14`); a line then its two points `+0x2C`, `+0x38`; a point only its position. |
| `0x173050`, `0x173140` | `cam_volume_sphere_read`, `cam_volume_box_read` | read | A volume: type 0 or 1 at `+0x28`, then position, scale and rotations as above. |

## The bounds and the volumes

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x16E5D0` | `cam_bound_ellipse_place` | read | An ellipse bound's placing (slot `+0x30`; no bound action on the disc has one). The camera's point into the ellipsoid's unit frame: scaled by 1 / scale, turned about Z by −r₀ (`+0x0C`), Y by −r₂ (`+0x14`), X by −r₁ (`+0x10`), less the position. Inside (\|q\|² < 1) nothing changes; else q normalised (onto the surface) and taken back (position, X r₁, Y r₂, Z r₀, scale) into the camera's place, w 1: the camera is kept inside the ellipsoid. |
| `0x16F0D8` | `cam_bound_box_place` | read | A box bound's placing (none on the disc). The point into the box's frame by the rotations and position only (no scale); each axis (X, Y, Z: copied from `0x4FEB40`… into `0x4C4E50` the first time, flag gp+0x1D78) clamped to ± the scale (below −s: moved to −s; above s: to s, both from the coordinates before clamping); then taken back. The camera is kept inside the box. |
| `0x1702B0`, `0x170820` | `cam_bound_line_point_a`, `cam_bound_line_point_b` | read | A line bound's point A (`+0x2C`) or B (`+0x38`) in world space: translated to the position, turned about X by r₁, Y by r₂, Z by r₀, scaled (as the port's line already does). |
| `0x170D90` | `cam_spline_action_point` | read | `(out, action, i)`: the spline action's control point i (`+0x28` + 12 i) through the same transform. |
| `0x172018` | `cam_volume_push_out` | read | The volumes' slot `+0x40` (camera.md called it their destructor): `(out, volume, point, f12 tolerance)`. The volume's bounding box (slot `+0x30`), its centre c, d = point − c; from the point, while inside (slot `+0x38`) the inner end is kept and the next try is c + d × 2, 4, 8…; then int(ln(\|outer − inner\| / tolerance)) + 1 bisections; out = the outer end: the nearest point outside along the ray from the box's centre. Nothing in the camera code calls the slot. |
| `0x172230`, `0x1728B0` | `cam_volume_sphere_radius`, `cam_volume_box_radius` | read | Slot `+0x30`, the same code for both: the box position ± the largest scale (`0x173230`) on every axis. A box volume's corner can reach past it (\|scale\| > its largest component), so the octree holds a box trigger by a cube that may not cover its corners. |
| `0x1762E0`, `0x176360` | — | read | The root algorithm class's deleting destructor (vtable `0x45BA00` back) and empty slots; slot defaults: π/4, `&0x4FEB20`, and a thunk calling its own `+0x28`. |
| `0x176398` | `cam_script_base_delete` | read | The script base's deleting destructor (`0x45C4D8` slot `+0x08`). |
| `0x1763C8` | — | read | The script kinds' `+0x30`: the look-at `+0x20` copied out. |
| `0x1763D8`, `0x176408`, `0x176438`, `0x176468` | — | read | The manual, target, subject and algorithmic kinds' deleting destructors (root vtable back, freed on bit 0); after the last, empty slots and getters of `+0x80` and `+0x18`. |
| `0x1764B0`, `0x1764B8`, `0x1764C0`, `0x1764C8`, `0x1764D0` | — | read | Every bound's and volume's accessors (slots `+0x08`…`+0x28` of `0x45BE08`…`0x45C010`): the position (`this`), the rotations `&+0x0C`, `&+0x10`, `&+0x14`, the scale `&+0x18`. `0x1764D0`'s range then holds the default constructors of the volume base (vtable `0x45BFC0`), the sphere (`0x45BF70`, type 0) and the box (`0x45BF20`, type 1): the position the vector at `0x4FEAD8`, rotations 0, scale 1. |
| `0x176668` | — | read | The ellipse's slot `+0x48`, empty; then the default constructors of the ellipse (`0x45BEC8`, type 0), box (`0x45BE88`, 1) and line (`0x45BE48`, 2; both points from `0x4FEAD8`) bounds, and the line's point accessors `&+0x2C`, `&+0x38`. |
| `0x176878` | — | read | The point bound's placing: its position, w 1. |
| `0x1768B0`, `0x1768D8` | — | read | Slot `+0x08` of two small classes (vtables `0x45BDF0`, `0x45BDD8`, after the string "Camera Box Trigger"): free the buffer at `+0x08`. |

## The Bounded camera's base

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x173278` | `cam_bounded_base_new` | read | The root's constructor, vtable `0x45C0E8`, id 0x5A, the eye `+0x40` from `0x4FEB30`, yaw and pitch `+0x50`, `+0x54` 0, and its numbers: `+0x58` 0.8, `+0x5C` 10.3, `+0x60` 1.1, `+0x64` 5, `+0x68` 10, `+0x6C` 70, `+0x70` 400, `+0x74` 0, `+0x78` 20 (gp−0x6434…). |
| `0x173328` | `cam_bounded_base_delete` | read | Root vtable back, freed on bit 0. |
| `0x1736E8`, `0x174810` | `cam_bounded_base_rereset`, `cam_bounded_rereset` | read | Slot `+0x20` of the base and of the Bounded camera: the target's rider's (`+0x30` → `+0x04`) movement state (its `+0x6C0` object's slot `+0x38`) handed to the class's own reset (`+0x18`), as `cam_algo_rereset`. |
| `0x173750` | `cam_bounded_base_compute` | read | The base's compute (slot `+0x28`; the Bounded camera overrides it, camera.md). From the target: the hips P (`+0x0C`), the velocity V (`+0x1C`), the forward F (`+0x24`). The look-at `+0x20` = P + Z × `+0x6C` + F × `+0x74`. With D = look-at − eye: the yaw = D's heading + wrap(F's heading − D's heading) × `+0x5C` / 60 (wrap to ±π as `angle_wrap_pi`); e = `+0x70` − \|D\|, and when \|e\| ≤ 5,000, e × s / 60 with s = \|V\| × 0.0072 + 8 when s ≥ 20, else e / 3 (gp−0x63F8…); the pitch = D's elevation (of −dz) + wrap(−F's elevation × `+0x58` + `+0x78` × 0.017453294 − it) × `+0x60` / 60; the eye `+0x40` = look-at − (cos p cos y, cos p sin y, −sin p) × (\|D\| + e). Then the yaw `+0x50` follows look-at − eye's heading by wrap(…) × `+0x64` / 60, the pitch `+0x54` its elevation by (… − it) × `+0x68` / 60 (not wrapped). |
| `0x173EB0` | `cam_bounded_eye_quat` | read | Slot `+0x10` of both: `cam_free_eye_quat`'s code on the eye `+0x40`, pitch `+0x54` and yaw `+0x50`. |
| `0x174248` | `cam_bounded_delete` | read | The Bounded camera's: vtable `0x45C078`, then `cam_bounded_base_delete`. |

## The octree walk

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1748B8` | `cam_octree_collect_partial` | read | `(_, (player's inside list, its target), box, node, cell)`: every type-4 entry on the node's list (`+0x28`, next at `+0x00`, type `+0x08`, the trigger `+0x0C`) whose volume (trigger `+0x08`) holds the rider's position (slot `+0x38`; the rider interface's `+0x2C`) is marked inside (`+0x0C` = 1, found by `cam_trig_inside_find`) or added (`cam_trig_inside_add`). Then, unless the cell's level is 11, the children (cell coordinates × 2, + 1, level − 1, size 2^(level+126) as a float's exponent), each its cell grown by 0.2 (gp−0x631C…) tested strictly against the box per axis, in the order 0, 1, 3, 2, 6, 7, 5, 4 (as [world.md](world.md)'s walkers): one that the box overlaps on all three axes is walked again by this function, unless the box covers its grown cell wholly on all three (box start below the grown start and end above the grown end), when its own entries are tested and its eight children go to `cam_octree_collect_all`. The rider's box is a point, so the wholly-covered case never happens in play. |

## Static constructors and debug stubs

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x167428`, `0x174878`, `0x177680` | — | read | Empty variadic functions (they save their register arguments and return: debug prints compiled out). |
| `0x167468` | `cam_static_init` | read | `(1, 0xFFFF)` only: a table of RGBA colours (components 0–1) at `0x4C4A20`–`0x4C4D9C` from gp−0x689C on, which nothing else reads (the same table each camera unit carries, below); byte pairs 0x0000…0x0D0D at gp+0x1CD0–gp+0x1D40 (written only here); the axis-swap matrix at `0x4C4DA0` (rows (0, 0, 1, 0), (−1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 0, 1)), used by `cam_view_matrix` and `cam_object_look_at`; the shake rows (`cam_shake_rows_init`); both players' camera choice 0x3D (gp+0x1D60, +0x1D64); gp+0x1D50 = −1. It doesn't write the axis vectors at `0x4FEB20` (camera.md says it does). |
| `0x168308` | `cam_static_ctor` | read | `.ctors`: `cam_static_init(1, 0xFFFF)`. |
| `0x175A90` | `cam_trig_static_init` | read | With `(1, 0xFFFF)`: the unit's copy of the colour table (`0x4C4EB0`–`0x4C522C`, read nowhere else), gp+0x1D80 = −1, and `cam_trigman_new(0x4C5230)`; with `(0, 0xFFFF)`: `cam_trigman_delete(0x4C5230, 2)`. |
| `0x176A98`, `0x176AB8` | `cam_trig_static_ctor`, `cam_trig_static_dtor` | read | Its `.ctors` and `.dtors` callers. |
| `0x1776C0`, `0x178FC8` | `cam_unit3_colours_init`, `cam_unit4_colours_init` | read | `(1, 0xFFFF)`: the colour table again, at `0x4C52A0`… and `0x4C5610`… (camera.md's "vec4 constants"); nothing else. |
| `0x177EA0`, `0x1797A8` | — | read | Their `.ctors` callers. |

## Mistakes in other docs

- camera.md, *The code's layout*: `cam_static_init` doesn't write the axis vectors at `0x4FEB20`; it writes the colour table, the axis-swap matrix `0x4C4DA0`, the shake rows and the choices (above).
- camera.md, *The three controllers*: the free cameras turn at 0.628 × max(input 0x34, 2) rad/s, not 0.628 rad/s.
- camera.md's table: `0x172018` is not the volumes' destructor but their slot `+0x40` (`cam_volume_push_out`); the "Algorithmic one clamps to ±3,000" is two unreferenced clamp helpers after its quaternion, which is the same as the other kinds'; the algorithmic kind's compute and reset are read above.
- camera.md's `cam_jitter_step_roll` row says "the same way" as the side and up channel: the roll channel redraws its target until it differs from the last by at least 0.5 (whether `cam_jitter_step_xy` does too is that function's row; its doc says only "new random targets").
- nis.md, *The kinds' curves*: the manual camera's orientation turns by the pitch's negative about Y.

## For the port

- `ssx3_race::camera`'s bound placing leaves the ellipse and box bounds out (`Bounded::place`): read now (above) if a bound with them is ever placed; the disc's bound actions are points and lines, so nothing differs in play or replays.
- The algorithmic script camera (`nis.rs`, "isn't ported") is now read (`cam_scriptalgo_reset`, `cam_scriptalgo_compute`, the eye blend and per-second step limit); no race intro uses it. The kinds' roll and jitter, which the port leaves out, are read here too (`cam_jitter_step_roll` redraws until 0.5 apart; `rand_clock`, not reproducible).
- `camera::Triggers::step` tests every live trigger by its volume; the game finds them through the octree (`cam_octree_collect_partial`), so the inside list is in octree order (children 0, 1, 3, 2, 6, 7, 5, 4) and a box trigger is held only by the cube of its largest scale. All six triggers live in play are spheres, so play can't differ; replays with several triggers entered on one tick, or box triggers entered by their corners, could. Ported 2026-10-12 (`camera::Triggers`): the triggers filed by `cam_triggers_set_modes` (`0x16CFB8`: in the block's order, those taken out removed, those newly live inserted by their `+0x30` box) in an octree of their own (`ssx3_fx::octree`, whose key and walk are the world's), walked for the rider's point as `cam_trigger_test` (`0x16D390`) walks the world's (the rest of the world's third list doesn't change the triggers' order), each found put on the head of the inside list (`cam_trig_inside_add` `0x16C788`), the leaving and entering loops down that list.
- The free (debug) cameras aren't in the port; their speed scaling is above if they are wanted.
