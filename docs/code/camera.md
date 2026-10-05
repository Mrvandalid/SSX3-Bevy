# The camera

Each player's camera object (vtable `0x45B4A8`, built by `0x15DCE0`; one at `0x15972D0` in the RAM snapshots) holds three controllers (manual `+0xA4`, chase `+0xA8`, script `+0xAC`) and a target, `RiderCameraTarget` (8 bytes: vtable `0x45B3C8`, the rider). The chase controller runs a stack of camera *algorithms* blended by weight; the default is the chase camera chosen (Near, Mid or Far). Every race starts in **Mid** (id 0x3D): the controller's pre-step forces it once (below), and the pause menu's camera option (`0x1FA280` → `cam_ctrl_choose`) changes it. A stall's arc brings in the SPOKE algorithm; course camera triggers switch algorithms in six places in play (most of the rest are replay cameras). Ported in `crates/ssx3-ride/src/camera.rs`.

**The field of view** is the horizontal half-angle: the renderer's projection (`render_set_projection`, `0x376798`, called with the camera object's fov, near and far) scales x by (viewport width / 2) / tan(fov) and y by 4/3 more (`gp−0x27B8`, 1.3333, the 4:3 picture on the 512 × 512 frame buffer), so the vertical half-angle is atan(0.75 tan(fov)). Mid's 0.754 is 86° across and 70° high.

## The target (`RiderCameraTarget`, vtable `0x45B3C8`)

By the vtable slot the callers use: `+0x0C` the **hips** bone's world position (`0x11FF48`: bone `Rider+0x89C`, named "hips", in the model's bone array `[+0x780]+0x2C`, 0x20 bytes a bone, position first); `+0x14` the rotation (`Rider+0x120`); `+0x1C` the velocity (through the rider's movement object `+0x6C0`); `+0x24` the forward (`+0x1B0`); `+0x2C` `+0x1A0`; `+0x34` the up (`+0x1C0`); `+0x3C` the lean (`+0x1F0`); `+0x44`/`+0x4C` the ground normal and the one before (`+0x370`, `+0x380`); `+0x54`/`+0x5C` the arc's tangent and point (`machine+0x130`, `+0x140`); `+0x64`/`+0x6C`/`+0x7C` the landing predictor's landing time, the time to it, and `+0x9C` − now; `+0x74` the predictor's `+0x40`; `+0x84` `Rider+0x3C0`; `+0x8C` the boost (`+0x2FC`); `+0x94` the crouch (`+0x220`); `+0x9C` a landing predicted; `+0xA4` the surface (`+0x438`); `+0xAC` the ollie's kick (`+0x5A4`); `+0xB4` `+0x5A8`; `+0xBC` the angle at the landing between its normal and the direction (`0x15F7F0`); `+0xC4` `+0x5AC` (set on special rail objects in `rail_step`).

## The algorithms (`0x15D0E8`, by id)

A factory by id: 0 and most others (0x3D among them) → **DEFAULT_3** (`0x176DD8`, vtable `0x45C658`), 1/0x3E → DEFAULT_4 (`0x1770D8`, `0x45C5E0`), 2/0x3C → DEFAULT_2 (`0x176AD8`, `0x45C6D0`), 7 Idle, 9/10 Mid Right/Left, 0xB Manual, 0xD Lazy, 0x12–0x19 Direction N…NE, 0x20 Look Back, 0x21–0x28 Relative (at angles × gp−0x6CD4), 0x29 Matrix, 0x42 SPOKE, 0x44 POST_RACE_1, 0x5B the Bounded camera (the SUPERPIPE chase in a half-pipe event), 0x5C the Spline camera, 0x5E–0x61 Relative at fixed angles. The options' Near, Mid and Far are 0x3C, 0x3D and 0x3E; a debug selector (`0x26EB00`, table `0x445038`) cycles 0x5D, Manual, Near, Mid, Far, the Relatives.

The chase algorithms share a base class (vtable `0x45B7E0`, 0x390 bytes); each variant overrides its compute method (`+0x28`) with its own numbers, its reset (`+0x18`) and its starting height (`+0x68`). Each tick the controller calls `+0x48` (`0x162558`), which runs `+0x28` and then `+0x40`.

**Reset** (`0x166CD0`, then the variant's `0x177050`): the travel direction `+0x80` = normalize(forward × 559.7 − Z × 300) (`0x1665C0`), the last velocity worth keeping `+0x1B0` = the forward, the smoothed horizontal velocity `+0x100` = the velocity's, `+0x1C0` = 2 × the forward, the height term `+0x1D4` = 61.7, the fov scale 1, the stall timer `+0x1E0` 10, the stopped camera half faded in (`+0x300` = 1, `+0x248` = 0.5) on an offset 250 × the forward (`+0x1A0`), the rest zero; then one compute.

**The compute** (DEFAULT_3 `0x176E80`; DEFAULT_2 `0x176B80` and DEFAULT_4 `0x177180` differ only in the numbers, below) fills a 112-byte frame context and runs these stages, each followed by the sanity check `0x1681C0` (the camera within 20 cm of the look-at: put back to the hips − forward × 200 + Z × 50, looking at the hips):

1. `0x1625D8`: the velocity, or the one kept when slower than 27.8 cm/s; its horizontal part is smoothed, `+0x100` = k × itself + (1 − k) × it, with k from p1 to p2 as the travel's |z| goes from p3 to p4 (p5–p8 on surfaces 2, 3 and 13), and in the air a horizontal speed under 27.8 cm/s keeps the old one; with the vertical part, the **camera velocity** (ctx `+0x20`) and its speed (`+0x44`). The context also takes the mode flags (rail, tumble, arc, air), the boost and crouch, and the camera's position.
2. `0x162A08`: a counter since the last stall arc (to 820 ticks), a factor falling from 1 after 120 ticks (unused by these stages).
3. `0x162A90`: on the first tick in the air (context `+0x60`, physics mode 1; `+0x2D4` set), with the camera velocity's z over 0.85 of its length and the previous ground normal's z under 0.1 (off a near-vertical wall), the quarter-pipe pivot is asked for (`+0x2D0`, its timer `+0x22C` = 0); and unless a landing bump runs, after more than 30 ticks since the last tick in the air (`+0x2CC`, the game tick) the takeoff countdown `+0x2C4` = 15. Each tick in the air `+0x2CC` = now. Back on the ground `+0x2D4`, `+0x2D0` and `+0x2D8` are cleared.
4. `0x162BF0`: the look-at (`+0x20`) = the hips.
5. `0x162CE8`: faster than 27.8 cm/s, the **travel direction** `+0x80` follows the camera velocity: the angle θ between them, x = max(0, θ − 0.1908), filtered (`+0x340`–`+0x388`: y = y₋₁ + (x − y₋₁) × 0.01139 + (x₋₁ − x) × 0.001279), w = (1 − clamp(2.5214 y, 0, 1)) × 0.03946 + 0.95553, `+0x80` = w × itself + (1 − w) × the velocity's direction: slow to follow while it turns little, faster when it turns a lot.
6. `0x163080`: the **distance**: s = max(0, speed − p3), d = p1 + p2 × s^1.5 / 10⁴ (at most 5 p1), plus a boost kick (p4 × √boost when the boost rises, less p5 a tick); `+0x1D0` follows it by p6 growing, p7 shrinking. The camera = the look-at − the travel direction × the distance.
7. `0x1632E0`: the **height**: s = max(0, speed − 1388.9); the tuck term t² × p4 × (crouch − 0.5), t from 0 at 833 to 1 at 1667 cm/s (held in the air); Z = p1 × s^1.5 / 10⁴ − p2 + max(the tuck term, p3 × √boost); `+0x1D4` follows Z by p5; the camera's z −= it (up at low speed, down at speed).
8. `0x163420`: the **field of view** `+0x00` = p2 × π/4 × a scale following p1 × speed² × 10⁻⁷ + 1 + (p3 − 1) × boost (here always 1), by p4 on the snow, 0.999 off it, 1 in the air.
9. `0x1634C0`: after a stall arc, the camera blends back over 2.0 s (smoothstep) from where the arc left it; a vertical offset `+0x2B8` decays by 0.96 a tick.
10. `0x162C00`: the **look-at height**: `+0x1E4` follows p1 + p2 × min(1, (speed − 1388.9) × 0.000514) + p4 × boost + p3 × crouch (held in the air) by p5; the look-at's z += it.
11. `0x163668` (p1–p4 below): **the takeoff and landing bumps**, vertical offsets for the look-at and the camera along two fixed curves (natural cubic splines through 13 points, `0x31D1C8`/`0x31D2A8`, solved by `0x31D378`, read by `0x31D9A8`): the look-at's (0, 0), (0.33, −121.1), (0.66, −217.7), (1.0, −255.0), (1.33, −250.6), (1.66, −193.4), (2, −63.0), (2.33, 110.8), (2.66, 307.5), (3, 496.5), (3.33, 689.7), (3.66, 820.5), (4, 849.4) and the camera's (0, 0), (0.33, −22.1), (0.66, −34.6), (1, 13.8), (1.33, 92.1), (1.66, 213.2), (2, 383.5), (2.33, 624.3), (2.66, 813.1), (3, 977.7), (3.33, 1,071.0), (3.66, 1,104.8), (4, 1,131.4): down, then up, so the camera lags the rise and holds over the fall. In the air without the pivot: the countdown falls by 1; while it's above 0, a landing predicted (target `+0x9C`) ends it (0), the landing bump starting at (16 − the count) / 60 s. At 14 (the first air tick) the **takeoff bump** starts: the kick's share k = clamp((kick − 300) / 200, 0, 1) (target `+0xAC`, `Rider+0x5A4`), the curves × p1 × p3 × k over 4 s (`+0x31C`, `+0x328`). At 0 the **landing bump**: with the flight's time T (target `+0x64`), the curves × p3 × k × smoothstep((T − 1.7) / 1.1) (0 under 1.7 s), their x × T/4 (`+0x304`, `+0x310`), to end at T. Each tick the takeoff bump's time goes on by 1/60 s to 4, the landing bump's to T, and the values are read off; the landing's weight w = min(1, its time / p2). The first tick on the ground sets a decay: f = clamp(the takeoff time − 1.2, 0, 1), v = f p4 + (1 − f) 0.93, then with the landing's angle a (target `+0xBC`, `0x15F7F0`: between the landing normal and the way in; 0 square, π/2 grazing) and g = clamp((a − 1.05) / 0.35, 0, 1), v = g (v + (1 − v)/2) + (1 − g) v; the bumps stop and each tick on the ground the four values × v. The look-at's z += D (w × landing + (1 − w) × takeoff), the camera's likewise, with D = the distance / 300; then the camera is put back at its old distance (at least 50 cm) from the look-at.
12. `0x1648E8` (p, 1.527 s): **the quarter-pipe pivot**. While asked for and not yet set up, its timer counts; once a landing is predicted: L = look-at − camera; the pivot's time T = max(2.3, the landing time − the timer); with N the launch direction (target `+0x84`, `Rider+0x3C0`: the ground normal's horizontal direction at the ollie, `rider_ollie`), a side s = normalize(Z × N) turned toward the camera velocity, × |L|; R = L mirrored across the plane of N, its z negated (s if that's zero), then 0.8 R + 0.2 s, scaled to |L|; A = R's part along N; when R − A is under 200 cm, R moves 200 cm further out sideways and 100 down; the axis normalize(L × R), the angle between L and R, and a curve through (i/8, y) for y = 0, 0.064, 0.308, 0.553, 0.658, 0.729, 0.827, 0.941, 1, clamped flat at the ends (`0x31D200`). Each tick the time u goes on by 1/60 s; before T, with c = the curve at u/T, the offset is L turned by c × the angle about the axis and the shift c × A; the look-at moves to the hips by smoothstep(u / 0.3T); the camera = the look-at − the offset + the shift. Off the ground no more is asked; on it, over p the look-at and camera come back from the hips and that offset (smoothstepped); a pivot starting while that runs blends from where it was. Last, the camera keeps at least 0.6 of its distance at the stage's start.
13. `0x164710`: on a rail, the camera is drawn (by 1 − p2 a tick) toward p1 above the point the distance behind along the velocity.
14. `0x164230`: with the target's `+0xC4` flag (special rails), a side view: out 300 cm, up 100, 600 to the side, faded in at 0.02 a tick.
15. `0x164418`: slower than 15 km/h on the snow (not in the air or an arc), a **stopped camera** fades in over 1.5 s: it keeps the offset it had when it slowed and looks at the hips; it fades out over 1.5 s once faster.

The numbers (gp-relative tables at `gp−0x61D8`… for DEFAULT_2, `gp−0x6120`… DEFAULT_3, `gp−0x6064`… DEFAULT_4):

| | DEFAULT_2 (Near) | DEFAULT_3 (Mid) | DEFAULT_4 (Far) |
|---|---|---|---|
| 1 | 0.271, 0.9, 0.294, 0.851; 0.85, 0.97, 0.1, 0.6 | same | same |
| 6 distance | 222.8, 5.916, 76.69, 5.25, 1.767, 0.924, 0.907 | 300.9, 11.55, 76.69, 10.76, 1.767, 0.924, 0.907 | 505.8, 11.55, 76.69, 11.38, 1.767, 0.924, 0.907 |
| 7 height | 5.749, 27.04, 8.820, 7.998, 0.978 | 11.68, 31.23, 11.39, 9.335, 0.978 | 13.02, 98.85, 12.29, 13.06, 0.978 |
| 8 fov | 0, 0.9652, 1, 0.95 | 0, 0.9599, 1, 0.95 | 0, 0.9653, 1, 0.95 |
| 10 look-at | 57.04, 1.552, 10.38, 10.07, 0.924 | 31.10, 0.3747, 12.33, 10.59, 0.924 | 50.03, 2.578, 13.98, 10.75, 0.924 |
| 11 bumps | 1.841, 2.495, 0.0949, 0.8547 | 1.811, 2.495, 0.1364, 0.8537 | 1.879, 2.495, 0.1021, 0.8600 |
| 12 pivot | 1.527 | 1.527 | 1.527 |
| 13 rail | 120.9, 0.971 | 146.4, 0.971 | 167.9, 0.971 |

The RAM snapshots agree: the field of view 0.754, the look-at height 31.2, the camera about where stages 6 and 7 put it (the pose a frame ahead of the camera).

## SPOKE (id 0x42, `0x177EC0`, vtable `0x45C8E8`)

For stalls and some triggers. **Compute** (`cam_spoke_compute`, `0x178278`): stage 1 with the chase numbers (the camera velocity); the fov π/4; d = |look-at − camera| (last tick's); w = 0.988 × (1 − clamp((d − 150) / 1,350, 0, 1)), its square root in physics mode 5 (the arc: slower); camera = w × camera + (1 − w) × the aim; the look-at = P + Z × 37. P (`cam_spoke_point`, `0x177F68`) = 0.2 × the root (the movement object's position) + 0.8 × the hips. **The aim** (`cam_spoke_aim`, `0x178030`): a direction, in mode 5 the arc's tangent (target `+0x54`), else the camera velocity; under 0.01 long the forward, else normalized; the smoothed direction `+0x390` = normalize(0.96 × itself + 0.04 × it) (it alone if that's under 0.02 long); the aim = P + Z × 30 − 250 × `+0x390`. **Reset** (`cam_spoke_reset`, `0x178450`): `+0x390` = the forward; the camera = the aim by the target's velocity; the look-at = P + Z × 37; the chase base reset (`0x166CD0`) and travel direction (`0x1665C0`, 559.7 and 300); one compute. No sanity check.

## The Bounded camera (id 0x5B, `0x174200`) and the others

A bound action's camera (replays only; in a half-pipe event a line bound gets the SUPERPIPE chase, `0x178590`, instead). **Its tick** (`cam_bounded_update`, `0x174270`) copies the action's numbers (the fov `+0x14`, the look-at height `+0x18`, `+0x10`, `+0x1C`, the look ahead `+0x20`); the look-at is the action's fixed point when its flag `+0x24` is 1, else the hips + forward × the look ahead + Z × the height; the bound object's method `+0x34` then places the camera: a **point** bound puts it on the point, a **line** (`0x16FC28`) projects it onto the line through the two transformed points (unclamped); then yaw and pitch toward the look-at. **Reset** (`cam_bounded_reset`, `0x174520`, via `0x173358`) first stands the camera `+0x10` (400) back from the look-at along the forward's heading, pitched by the forward's pitch × `+0x58` and `+0x1C`. So in a replay the point triggers are fixed cameras with long lenses (fov 0.24–0.52) watching the rider go by.

Not read: Idle (7), Mid Right/Left (9, 10), Manual (0xB), Lazy (0xD), Direction (0x12–0x19), Look Back (0x20, read in part: the chase stages with its own numbers, then a side offset and the camera turned to look back past the hips), Relative (0x21–0x28, 0x5E–0x61), Matrix (0x29), POST_RACE_1 (0x44), Spline (0x5C). In play only the triggers and the debug selector ask for them, and no live trigger does.

## The controller and the camera object

The chase controller (`0x161A18`, vtable `0x45B528`) keeps the algorithms in a list of entries (`cam_list_push`, `0x15C9F8`, 0x1C bytes: the algorithm, its weight, its rate, the weight smoothstepped, the next), the newest on top. `+0x18` the top's id, `+0x24` the chosen id (mirrored in `gp+0x1D60` per player), `+0x30` flags (bit 0 a trigger's camera holds, bit 1 the debug selector's, bit 2 the stall's), `+0x3C` the stall's SPOKE asked for.

- **Asking** (`cam_ctrl_request`, `0x1620D0`, with a rate a tick): 0x4C means the chosen id and clears bit 0; any other id is kept at `+0x28` and sets bit 0. Unless the debug bit is set it creates the algorithm (`cam_algo_create`, the rate forced to 1 under the debug bit): built by id, reset on the target, and pushed (`cam_ctrl_push`, `0x161EC8`): onto an empty list at weight 1; at rate 1 the list is emptied first and it goes in at weight 1; otherwise at weight 0 with its rate.
- **Choosing** (`cam_ctrl_choose`, `0x161F60`): the chosen id set (and `gp+0x1D60`), created at once unless any of the flags is set.
- **The tick** (`cam_ctrl_update`, `0x161C28`): first `cam_ctrl_prestep` (`0x161B20`): once per controller (`+0x1C` ≠ 0x3D and the top not 0x4A) it chooses 0x3D, Mid; then with the target's speed (× 0.036, km/h): in physics mode 5 (a stall's arc) and not yet asked, it asks for SPOKE (`cam_ctrl_stall_spoke`, `0x162218`: bit 2 set; with bits 0 and 1 clear, created at 1.2 / 60 a tick, in 0.83 s); asked already and faster than 35 km/h, the chosen camera comes back (`cam_ctrl_stall_back`, `0x162288`: bit 2 cleared; with bits 0 and 1 clear, created at 0.00667 a tick, over 2.5 s). Then the top ticks (`0x162558`: a reset first if `+0x2F0` is set; the compute, `+0x28`; the orientation, `+0x40`) and its weight w moves by its rate r toward 1 (to 1 within r of it); the smoothed weight is min(1, 3w² − 2w³). Each entry below falls by the top's rate toward 0 (to 0 within r); while it has weight it ticks too, and at 0 it's removed. After 10 s on the debug selector's 0x5D in a replay the chosen camera returns.

The camera object's update (`cam_object_update`, `0x15E6D8`): with one entry, its camera and look-at; with more, both averaged over the entries by their smoothed weights (those over 0.0001; a running average from the top), and the field of view, near and far by the plain weights. Then the yaw and pitch (`0x1666B0`; no roll) and a matrix (`0x167000`), and for the chase controller **the ground clearance** (`0x15EE70`): p = the camera + Z × an offset (`+0x460`); s = 1 / max(0.05, h / √(h² + L²)) (h, L the horizontal and full distances to the look-at); a capsule (radius 0.5) from p + Z × 300 s to p − Z × 300 s, 50 cm to one side, against the world: a surface below p (its normal up) keeps the camera 50 s above it; a ceiling above keeps it 50 s below; ground above p (the camera sunk in) lifts it through by up to 150 cm; a downward face below drops it; the offset decays by 0.97 a tick, and the camera keeps its distance to the look-at. A line-of-sight check follows only while the debug selector has forced an algorithm (controller flag 2). Then a boost shake by level (`0x15E4D0`, tables `0x4C4DE0`), and the near and far planes (30, 30,000).

## Camera triggers (ssb block kind 17)

Twenty blocks, one per location with triggers (Snow Jam: 49). Read by `0x16C298` (from `0x16C1E0`): u32 version (7), f32, u32 the trigger count, u32 (the next id); then each trigger: u32 id, u32 **modes**, its volume (u32: 0 a sphere, 1 a box; a position, a scale vec3, three rotation floats), and two actions (`0x171320`), each a u32 type: 0 **switch** (f32 time, u32 id), 1 **bound** (six floats: the time, 400, the fov, the look-at height, 25, the look ahead; a u32 flag, a vec3 fixed look-at; then a bound object (`0x171700`): u32 type 0 ellipse, 1 box (a transform each), 2 line (a transform and two vec3), 3 point (a position)), 2 **spline** (five floats, a transform and four control points), 3 none. The block ends in 0xDEADBEEF padding; every block parses to it (`ssx3_formats::world::camtrig`).

**Modes**: `cam_triggers_set_modes` (`0x16CFB8`, the manager at `0x4C5230`) puts into the world's octree (as entries of type 4) the triggers whose modes share a bit with its mask and takes the others out. The camera's set-up (`0x15DBC8`) passes 2 (play); starting a replay (`game_start_replay`, `0x26F5C8`, game state 7) and the debug selector pass 1. Of 846 triggers, 832 are live in replays (691 of them bound cameras, all but two points), nine in neither mode, and six in play (the one on location 11 in replays too), all spheres with a switch on entering:

| Location | Trigger | Enter | Leave |
|---|---|---|---|
| 1 | 0 | SPOKE over 1 s | the chosen camera over 1 s |
| 11 | 10 | SPOKE over 1 s | the chosen camera over 1 s |
| 22 | 1 | Mid (0x3D) over 3 s | none |
| 27 | 2 | SPOKE over 1 s | the chosen camera over 1 s |
| 36 | 0 | DEFAULT_3 (0x33) over 1 s | the chosen camera over 1 s |
| 36 | 1 | SPOKE over 1 s | the chosen camera over 1 s |

The RAM snapshots agree: on location 8 the octree held no camera triggers and the camera stack only Mid, the rider inside two replay triggers' spheres.

**The test** (`cam_trigger_test`, `0x16D390`, each tick from the rider's post-step `0x105398`, for a rider with `+0x874` and `+0x87C` set: the human players): the rider's position (the movement object's `+0x2C`) against the octree's eight top cells (`0x327E28`) and their trigger entries; a sphere (`cam_volume_sphere_contains`, `0x1722E8`) holds the point when q = S⁻¹ Rz(r₀) Ry(r₂) Rx(r₁) (p − position) has |q| ≤ 1 (S the scale, r the three rotation floats, standard rotations); the box's test (`0x172968`) isn't read. Each player keeps the triggers it's inside (`+0x14`) and a stack (`+0x1C`: count, the last pushed, the ids). Each trigger left comes off the stack (`cam_trigger_stack_remove`, `0x16D2D0`): with others still on it, the newest one's enter action applies again unless it's the last pushed (which isn't updated); with none, the trigger's leave action. Then each trigger entered is pushed (`0x16D2A8`, now the last pushed) and its enter action applies.

**Applying** (`cam_trigger_apply`, `0x16E248`, to the player's chase controller): a switch asks for its id, mapped (1 ↔ 2, 3 → 4, 4 → 7, 7 → 3, 9 ↔ 10, 0x21 → 0x29, 0x22–0x29 → one less, 0x2A → 0x4C the chosen camera, 0x2C–0x4B → two less; 0, 5, 6, 8 and 0xB–0x20 the same; others 0); a bound action asks for 0x5B, a spline 0x5C; at the rate 1 / time / 60 a tick (1, at once, for time 0).

## The port

`camera::Camera` is the controller and the camera object: the stack with its weights and blend, the stall's SPOKE, choosing and asking, and the ground clearance (the capsule as a ray, the side offset kept). `camera::Chase` transcribes the chase reset and stages 1, 3–13 and 15, with the Near, Mid and Far numbers (the board keeps the last ollie's kick and launch direction for 11 and 12); `camera::Spoke` SPOKE; `camera::Triggers` the triggers live in a mode set, their test and stack. Other ids fall to DEFAULT_3 (none is asked for in play). The game crate steps the triggers and the camera with the race at 60 Hz on your rider's hips as drawn, interpolates between steps, and draws with the vertical field of view from `camera::vertical_fov`; V cycles Mid, Far, Near in place of the pause menu. Not yet: stage 2 (unused by these stages), the side view (14, special rails only), the boost shake.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x15D0E8` | `cam_algo_create` | read | The factory. |
| `0x176DD8`, `0x176AD8`, `0x1770D8` | DEFAULT_3, 2, 4 constructors | read | |
| `0x176E80`, `0x176B80`, `0x177180` | their computes | read | The stages above. |
| `0x166CD0`, `0x177050`, `0x1665C0` | `cam_chase_reset`, … | read | Reset. |
| `0x1625D8`, `0x162A08`, `0x162A90`, `0x162BF0`, `0x162CE8`, `0x163080`, `0x1632E0`, `0x163420`, `0x1634C0`, `0x162C00`, `0x163668`, `0x1648E8`, `0x164710`, `0x164230`, `0x164418` | the stages | read | 1–15. |
| `0x1681C0` | `cam_sanity` | read | |
| `0x31D1C8`, `0x31D200`, `0x31D2A8`, `0x31D378`, `0x31D9A8`, `0x31D070` | `spline_init`, `spline_init_clamped`, `spline_add`, `spline_solve`, `spline_eval`, `spline_segment` | read | Cubic splines: natural, or clamped to end slopes. |
| `0x15F7F0` | `cam_target_landing_angle` | read | Target `+0xBC`. |
| `0x161A18`, `0x162010` | the chase controller | read | |
| `0x161C28`, `0x161B20`, `0x1620D0`, `0x161EC8`, `0x15C9F8`, `0x161F60` | `cam_ctrl_update`, `cam_ctrl_prestep`, `cam_ctrl_request`, `cam_ctrl_push`, `cam_list_push`, `cam_ctrl_choose` | read | Above. |
| `0x162218`, `0x162288` | `cam_ctrl_stall_spoke`, `cam_ctrl_stall_back` | read | |
| `0x162558` | `cam_algo_tick` | read | Reset if flagged, compute, orientation. |
| `0x177EC0`, `0x178278`, `0x178030`, `0x177F68`, `0x178450` | SPOKE: constructor, `cam_spoke_compute`, `cam_spoke_aim`, `cam_spoke_point`, `cam_spoke_reset` | read | |
| `0x174200`, `0x174270`, `0x174520`, `0x173358`, `0x16FC28` | the Bounded camera: constructor, `cam_bounded_update`, `cam_bounded_reset`, its placing, the line bound | read | |
| `0x15DCE0`, `0x15E6D8`, `0x15EE70`, `0x15E4D0`, `0x1666B0`, `0x167000` | the camera object (`cam_object_update`, …) | read | |
| `0x376798` | `render_set_projection` | read | The fov is the horizontal half-angle. |
| `0x15DED0`, `0x15F5D8`… | the target | read | |
| `0x16C298`, `0x16C498`, `0x172E88`, `0x171320`, `0x171700`, `0x171DC8` | the trigger reader | read | |
| `0x16CFB8`, `0x16D228`, `0x16D248` | `cam_triggers_set_modes` (mask 2, mask 1) | read | |
| `0x16D390`, `0x16D2D0`, `0x16D2A8`, `0x16E248` | `cam_trigger_test`, the stack, `cam_trigger_apply` | read | |
| `0x1722E8`, `0x327E28` | `cam_volume_sphere_contains`, the octree cell test | read | |
| `0x26F5C8` | `game_start_replay` | read | State 7; trigger mask 1. |
