# The camera

Each player's camera object (vtable `0x45B4A8`, built by `0x15DCE0`; one at `0x15972D0` in the RAM snapshots) holds three controllers (manual `+0xA4`, chase `+0xA8`, script `+0xAC`) and a target, `RiderCameraTarget` (8 bytes: vtable `0x45B3C8`, the rider). The chase controller runs a stack of camera *algorithms* blended by weight; the default is the chase algorithm the player chose in the options (Near, Mid or Far; Mid, id 0x3D, in the snapshots). Course camera triggers switch algorithms in places. Ported in `crates/ssx3-ride/src/camera.rs` (the chase algorithms and the ground clearance).

## The target (`RiderCameraTarget`, vtable `0x45B3C8`)

By the vtable slot the callers use: `+0x0C` the **hips** bone's world position (`0x11FF48`: bone `Rider+0x89C`, named "hips", in the model's bone array `[+0x780]+0x2C`, 0x20 bytes a bone, position first); `+0x14` the rotation (`Rider+0x120`); `+0x1C` the velocity (through the rider's movement object `+0x6C0`); `+0x24` the forward (`+0x1B0`); `+0x2C` `+0x1A0`; `+0x34` the up (`+0x1C0`); `+0x3C` the lean (`+0x1F0`); `+0x44`/`+0x4C` the ground normal and the one before (`+0x370`, `+0x380`); `+0x54`/`+0x5C` the arc's tangent and point (`machine+0x130`, `+0x140`); `+0x64`/`+0x6C`/`+0x7C` the landing predictor's landing time, the time to it, and `+0x9C` − now; `+0x74` the predictor's `+0x40`; `+0x84` `Rider+0x3C0`; `+0x8C` the boost (`+0x2FC`); `+0x94` the crouch (`+0x220`); `+0x9C` a landing predicted; `+0xA4` the surface (`+0x438`); `+0xAC` the ollie's kick (`+0x5A4`); `+0xB4` `+0x5A8`; `+0xBC` the angle at the landing between its normal and the direction (`0x15F7F0`); `+0xC4` `+0x5AC` (set on special rail objects in `rail_step`).

## The algorithms (`0x15D0E8`, by id)

A factory by id: 0 and most others (0x3D among them) → **DEFAULT_3** (`0x176DD8`, vtable `0x45C658`), 1/0x3E → DEFAULT_4 (`0x1770D8`, `0x45C5E0`), 2/0x3C → DEFAULT_2 (`0x176AD8`, `0x45C6D0`), 7 Idle, 9/10 Mid Right/Left, 0xB Manual, 0xD Lazy, 0x12–0x19 Direction N…NE, 0x20 Look Back, 0x21–0x28 Relative (at angles × gp−0x6CD4), 0x29 Matrix, 0x42 SPOKE, 0x44 POST_RACE_1, 0x5B the Bounded camera (the SUPERPIPE chase in a half-pipe event), 0x5C the Spline camera, 0x5E–0x61 Relative at fixed angles. The options' Near, Mid and Far are 0x3C, 0x3D and 0x3E; a debug selector (`0x26EB00`, table `0x445038`) cycles 0x5D, Manual, Near, Mid, Far, the Relatives.

The chase algorithms share a base class (vtable `0x45B7E0`, 0x390 bytes); each variant overrides its compute method (`+0x28`) with its own numbers, its reset (`+0x18`) and its starting height (`+0x68`). Each tick the controller calls `+0x48` (`0x162558`), which runs `+0x28` and then `+0x40`.

**Reset** (`0x166CD0`, then the variant's `0x177050`): the travel direction `+0x80` = normalize(forward × 559.7 − Z × 300) (`0x1665C0`), the last velocity worth keeping `+0x1B0` = the forward, the smoothed horizontal velocity `+0x100` = the velocity's, `+0x1C0` = 2 × the forward, the height term `+0x1D4` = 61.7, the fov scale 1, the stall timer `+0x1E0` 10, the stopped camera half faded in (`+0x300` = 1, `+0x248` = 0.5) on an offset 250 × the forward (`+0x1A0`), the rest zero; then one compute.

**The compute** (DEFAULT_3 `0x176E80`; DEFAULT_2 `0x176B80` and DEFAULT_4 `0x177180` differ only in the numbers, below) fills a 112-byte frame context and runs these stages, each followed by the sanity check `0x1681C0` (the camera within 20 cm of the look-at: put back to the hips − forward × 200 + Z × 50, looking at the hips):

1. `0x1625D8`: the velocity, or the one kept when slower than 27.8 cm/s; its horizontal part is smoothed, `+0x100` = k × itself + (1 − k) × it, with k from p1 to p2 as the travel's |z| goes from p3 to p4 (p5–p8 on surfaces 2, 3 and 13), and in the air a horizontal speed under 27.8 cm/s keeps the old one; with the vertical part, the **camera velocity** (ctx `+0x20`) and its speed (`+0x44`). The context also takes the mode flags (rail, tumble, arc, air), the boost and crouch, and the camera's position.
2. `0x162A08`: a counter since the last stall arc (to 820 ticks), a factor falling from 1 after 120 ticks (unused by these stages).
3. `0x162A90`: entering the air rising faster than 0.85 of the speed off a near-vertical wall (the previous normal's z under 0.1): the quarter-pipe pivot (`+0x2D0`); the takeoff-bump counter `+0x2C4` = 15 after more than 30 ticks on the ground.
4. `0x162BF0`: the look-at (`+0x20`) = the hips.
5. `0x162CE8`: faster than 27.8 cm/s, the **travel direction** `+0x80` follows the camera velocity: the angle θ between them, x = max(0, θ − 0.1908), filtered (`+0x340`–`+0x388`: y = y₋₁ + (x − y₋₁) × 0.01139 + (x₋₁ − x) × 0.001279), w = (1 − clamp(2.5214 y, 0, 1)) × 0.03946 + 0.95553, `+0x80` = w × itself + (1 − w) × the velocity's direction: slow to follow while it turns little, faster when it turns a lot.
6. `0x163080`: the **distance**: s = max(0, speed − p3), d = p1 + p2 × s^1.5 / 10⁴ (at most 5 p1), plus a boost kick (p4 × √boost when the boost rises, less p5 a tick); `+0x1D0` follows it by p6 growing, p7 shrinking. The camera = the look-at − the travel direction × the distance.
7. `0x1632E0`: the **height**: s = max(0, speed − 1388.9); the tuck term t² × p4 × (crouch − 0.5), t from 0 at 833 to 1 at 1667 cm/s (held in the air); Z = p1 × s^1.5 / 10⁴ − p2 + max(the tuck term, p3 × √boost); `+0x1D4` follows Z by p5; the camera's z −= it (up at low speed, down at speed).
8. `0x163420`: the **field of view** `+0x00` = p2 × π/4 × a scale following p1 × speed² × 10⁻⁷ + 1 + (p3 − 1) × boost (here always 1), by p4 on the snow, 0.999 off it, 1 in the air.
9. `0x1634C0`: after a stall arc, the camera blends back over 2.0 s (smoothstep) from where the arc left it; a vertical offset `+0x2B8` decays by 0.96 a tick.
10. `0x162C00`: the **look-at height**: `+0x1E4` follows p1 + p2 × min(1, (speed − 1388.9) × 0.000514) + p4 × boost + p3 × crouch (held in the air) by p5; the look-at's z += it.
11. `0x163668`: the takeoff and landing bumps: spline curves (13 points, `0x31D1C8`/`0x31D2A8`) of vertical offsets for the look-at and the camera, scaled by the ollie's kick (300–500) or the time to the landing, played over the air time; then the camera is kept at least 50 cm from the look-at.
12. `0x1648E8`: the quarter-pipe pivot (stage 3's flag): the camera swings about the look-at over the predicted air time along a 9-point curve, and blends back over p1 (1.53) s on landing; then the camera kept at least 0.6 of its old distance.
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
| 13 rail | 120.9, 0.971 | 146.4, 0.971 | 167.9, 0.971 |

The RAM snapshots agree: the field of view 0.754, the look-at height 31.2, the camera about where stages 6 and 7 put it (the pose a frame ahead of the camera).

## The controller and the camera object

The chase controller (`0x161A18`, vtable `0x45B528`; its update `0x161C28`) keeps the algorithms in a list, the newest on top: the top one's weight rises to 1 at its blend rate (smoothstepped), the others' fall, and an algorithm whose weight reaches 0 is removed. `+0x24` holds the player's chosen id (from `gp+0x1D60`), `+0x2C` the current; `0x1620D0` requests an id (0x4C: back to the chosen one).

The camera object's update (`0x15E6D8`) blends the algorithms' views by weight, then turns the look into yaw and pitch (`0x1666B0`; no roll) and a matrix (`0x167000`), and for the chase controller applies **the ground clearance** (`0x15EE70`): p = the camera + Z × an offset (`+0x460`); s = 1 / max(0.05, h / √(h² + L²)) (h, L the horizontal and full distances to the look-at); a capsule (radius 0.5) from p + Z × 300 s to p − Z × 300 s, 50 cm to one side, against the world: a surface below p (its normal up) keeps the camera 50 s above it; a ceiling above keeps it 50 s below; ground above p (the camera sunk in) lifts it through by up to 150 cm; a downward face below drops it; the offset decays by 0.97 a tick, and the camera keeps its distance to the look-at. A line-of-sight check follows only while the debug selector has forced an algorithm (controller flag 2). Then a boost shake by level (`0x15E4D0`, tables `0x4C4DE0`), and the near and far planes (30, 30,000).

## Camera triggers (ssb block kind 17)

Twenty blocks, one per location with triggers (Snow Jam: 49). Read by `0x16C298` (from `0x16C1E0`): u32 version (7), f32, u32 the trigger count, u32 (the next id); then each trigger: u32 id, u32 (1 for most, 0 or 2 for some), its volume (u32: 0 a sphere, 1 a box; a position, a scale vec3, three rotation floats), and two actions, each a u32 type: 0 **switch** (f32 time, u32 id), 1 **bound** (six floats, u32, vec3, then a bound object: u32 type 0 ellipse, 1 box, 2 line (the transform and two vec3), 3 point (a position only); the others a transform), 2 **spline** (five floats, a transform and four control points), 3 none. The block ends in 0xDEADBEEF padding; every block parses to it.

Each tick, for a human player (`0x105398` from the ground post-step → `0x16D390`), the rider's position is tested against the triggers (an octree of eight categories; volumes by their vtable `+0x3C`): a trigger just entered applies its first action and goes on a stack; one left applies its second, or the first action of the trigger beneath it on the stack. Applying (`0x16E248`): a switch requests its id (mapped: 0x2A → 0x4C, the chosen camera; 0x2C–0x4B → 0x2A–0x49; 0x21 → 0x29; …) blended over the action's time × a constant; a bound action requests 0x5B (the Bounded camera, which reads the action), a spline 0x5C. Not ported yet.

## The port

`camera::Chase` transcribes the reset, stages 1, 4–10, 13 and 15 and the final 50 cm, with the Near, Mid and Far numbers, and the ground clearance (the capsule as a ray, the side offset kept); the game crate steps it with the race at 60 Hz on your rider's hips as drawn, interpolates between steps, and treats the field of view as vertical (V cycles Mid, Far, Near). Not yet: the bumps (11), the quarter-pipe pivot (12), the side view (14), the triggers and their algorithms, the boost shake.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x15D0E8` | `cam_algo_create` | read | The factory. |
| `0x176DD8`, `0x176AD8`, `0x1770D8` | DEFAULT_3, 2, 4 constructors | read | |
| `0x176E80`, `0x176B80`, `0x177180` | their computes | read | The stages above. |
| `0x166CD0`, `0x177050`, `0x1665C0` | `cam_chase_reset`, … | read | Reset. |
| `0x1625D8`, `0x162A08`, `0x162A90`, `0x162BF0`, `0x162CE8`, `0x163080`, `0x1632E0`, `0x163420`, `0x1634C0`, `0x162C00`, `0x163668`, `0x1648E8`, `0x164710`, `0x164230`, `0x164418` | the stages | read | 1–15. |
| `0x1681C0` | `cam_sanity` | read | |
| `0x161A18`, `0x161C28`, `0x1620D0`, `0x162010` | the chase controller | read | |
| `0x15DCE0`, `0x15E6D8`, `0x15EE70`, `0x15E4D0`, `0x1666B0`, `0x167000` | the camera object | read | |
| `0x15DED0`, `0x15F5D8`… | the target | read | |
| `0x16C298`, `0x16C498`, `0x172E88`, `0x171320`, `0x171700`, `0x171DC8` | the trigger reader | read | |
| `0x16D390`, `0x16E248` | the trigger test and actions | read | |
