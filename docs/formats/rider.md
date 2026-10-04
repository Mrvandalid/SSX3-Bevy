# Riders (`CHAR/`)

Parser: `ssx3_formats::rider::mpf`. Layout partly from SSX-Library (`FileHandlers/Models/SSX3/SSX3PS2MPF.cs`); the strip, chunk, weight and skeleton rules below were worked out on the retail disc and checked by triangle counts and by rendering.

## Contents
1. Files
2. Part file (`.mpf`)
3. Skeleton
4. Meshes and weights
5. Textures
6. Animation (`.afl`)
7. Open questions
8. Outfits (`BOLTPS2.DAT`)
9. Which clip plays when

## 1. Files

| File | Content |
|---|---|
| `CHAR/MDLPS2.BIG` | 1,025 part files, `<rider>_<part>.mpf`: `TopA`, `BottomA`, `BootsA`, `HandsA`, `HeadA` and their B/C… variants, add-ons (`HeadBolt…`, `TopBolt…`), accessories (`Backpack`, `Ponytail5`, `Antenna3`…), cutscene versions (`…_NIS`), boards (`board_…`) |
| `CHAR/<RIDER>TXP.BIG` | the rider's textures, `<rider>_<slot>_<variant>.ssh` |
| `CHAR/ANM.BIG` | animation: `basic.afl` (975 KB, 497 clips), `fe.afl` (front end) |
| `CHAR/BOLTPS2.DAT` | store and outfit data (§8; layout from SSX-Library `BoltHandler.cs`) |

File names use internal rider names: Allegra is `arielle`, Griff `grommet`, Nate `rocco`, Viggo `deiter`; the others match.

## 2. Part file (`.mpf`)

Header: u32 magic `0x0D`, u16 model count, u16 header size (12), u32 data base. Then one 96-byte header per model (a level of detail: `_H`, `_M`, `_L`, and `_Shdw` for the shadow mesh):

| Offset | Content |
|---|---|
| 0x00 | name, 16 bytes (can fill all 16, so `…_Shdw` may read `…_Shd`) |
| 0x10 | ten u32: data offset (from the data base), decompressed size, bones, IK points, material groups, mesh, materials, morph ids, weight lists, weight records (offsets into the decompressed block) |
| 0x44 | nine u16: weight records, weight lists, material groups, bones, materials, IK points, morph keys, **file id**, triangle count |

The model's block is RefPack-compressed (`10 FB`, decompressing to the stated size).

## 3. Skeleton

**The main skeleton (22 bones) lives in the top** (`TopA` etc., file id 0): hips, lower/middle/upper spine, neck, head, clavicle, bicep, bicep twist, forearm and hand on each side, thigh, shin and foot on each side. Other parts have no bones of their own, except accessories, which add one or two (file ids 1–63) parented to the main skeleton.

Bone record (80 bytes): name (16), i16 parent file id, i16 parent bone index (−1 for the root), i16, i16 id, 4 bytes, u32, position (vec4, cm, relative to the parent), rotation (quaternion **x, y, z, w**), and a fourth vector of ±1 per axis.

**Bind pose:** `world = parent · T(position) · R(rotation)`. The fourth vector is not a scale: drawn over the mesh, the skeleton fits exactly without it and is wrong with it. It's negative on mirrored bones, so it may matter for animation.

## 4. Meshes and weights

Positions are in model space: cm, Z up, hips at the origin. A rider stands 1.69 m (Allegra).

**Material groups** (20 bytes): u32 type (1 skinned, 17 shadow, 256 morphing), u32 material, u32, u32 entry count, entry table. An entry is (list offset, count); a list item is (offset of a chunk, −1). There's one level more indirection than SSX-Library describes.

**Chunks** are DMA chains of `cnt` tags (id 1), each followed by a packet of VIF codes. A batch inside a chunk is:

| UNPACK | Content |
|---|---|
| V4-32 | header: GIF tag; then strip count, two words not understood, vertex count; then **one strip length per quadword** |
| V4-16 | UV (4096 = 1.0), weight address (VU1 memory, `17 + 4·k`), a second address |
| V3-16 | normal, ÷ 32768 |
| V3-32 | position, float |

**Triangles:** each strip of length n gives triangles (i−2, i−1, i), alternating winding. Drop triangles with two equal positions (strip joins). With that rule, more than 98% of the non-shadow models on the disc match their stated triangle count exactly; the `retail_triangle_counts_match` test requires it.

**Weights:** each material-group **entry** uses one weight list, in order across groups, and all chunks of an entry share it (morph models have several chunks per entry). A vertex's weight record is `list[(address − 17) / 4]`: VU1 memory holds the weight matrices from address 17, 4 quadwords apart. The batch header's second word is *not* this base, although it often equals 17; reading the base from there left 166,000 vertices unweighted, which only showed once the rider moved. A record is a list of (i16 percent, u8 bone, u8 file id). **The bone byte is the bone's position in its file's bone list**, not its `id` field: vertices weighted to bone 10 sit at x = +52.8, beside `handleft` (position 10), not `handright` (id 10). Every vertex of every rider model on the disc resolves to at least one bone (the `retail_triangle_counts_match` test checks this).

**Morph models** (type 256: hands with 18 morph keys, cutscene faces with 27) store the base shape in the same batches; their morph packets are skipped.

## 5. Textures

A material is a 32-byte record whose first 4 bytes name a **texture slot**: `head`, `suit`, `boot`, `alph`, …. A slot is filled from `<rider>_<slot>_<variant>.ssh` (e.g. `arielle_suit_a01_a01.ssh`), using the image in it whose short name is the slot. The variant naming suggests outfit (`a01`, `b02`, …) and colour (`_a01`…); which variant each outfit uses is presumably in `BOLTPS2.DAT`. The viewer takes the first file per slot.

## 6. Animation (`.afl`)

Decoder: `ssx3_formats::rider::afl`. SSX-Library reads only the header. The keyframe encoding was worked out by reading the game's decoder in Ghidra (the channel lookup at `0x311040`, the decompressor at `0x312dd0`, the sampler at `0x312948` and the blender at `0x30efd8`, all in `SLES_516.97`), as PLAN.md §5 allows for loaders. This is a description of the layout in our own words; no code was copied. All 497 clips of `basic.afl` decode.

**Header (16 bytes):** u8, u8, u16 clip count, u32 pointer table offset, u32 offset of a table not yet understood, **u32 curve data base**.

**Clip (20 bytes):** u32 name hash, u32 first pointer (in 8-byte entries), u16 channel count, u16 **segment count**, u16 frame count, u16 frames per segment, u32.

**Pointer entry (8 bytes):** u32 offset of a curve block from the data base, u8 **part id** (the model part the channel drives: 0 the body, 1 the board bones, 2 the board's flex, 7 morphs, others accessories; the game's blender routes channels by it, `docs/code/anim.md`), u8 cache slot (runtime), u16 the segment's frame count. The entry for channel c, segment s is `first + c·segments + s`. Consecutive segments share their boundary frame: segment s covers frames `s·(n−1) … (s+1)·(n−1)` for n frames per segment.

**Timing:** 30 frames per second.

**Curve block:** u8 curve count N; N 4-bit curve kinds packed two per byte (high nibble first); per-curve parameters as **24-bit floats** (the top three bytes of an IEEE single); then sample streams. With t the frame within the segment:

| Kind | Parameters | Value |
|---|---|---|
| 0 | — | 0 |
| 1 | a | a |
| 2 | a, b | a·t + b |
| 3 | a, b, c | (a·t + b)·t + c |
| 4 | a, b, c, d | ((a·t + b)·t + c)·t + d |
| 5 | a, b, c, u16 k | a·t + b up to frame k, then continues with slope c |
| 6 | a, b | u8 sample per frame: s·b + a |
| 7 | a, b | u8 sample every second frame: s·b + a |
| 8 | a, b | u16 sample per frame: s·b + a |
| 9 | — | f32 sample per frame |

Sampled kinds interpolate linearly between frames. Each sampled kind has its own stream after the parameters, in the order 6, 7, 8, 9: one row per frame (per two frames for kind 7, with `(n−2)/2 + 2` rows), one value per curve of that kind. The kind-8 stream is aligned to 2 bytes and the kind-9 stream to 4, counted from the block start.

**Skeleton channel:** channel 0 drives the 22-bone skeleton with 69 curves: hip translation (x, y, z in cm, hips about 90 cm above the feet), then three rotation values per bone in skeleton order. A rotation value is an angle running round the circle as the value runs from 0 to 4, decoded as the game's blender does (its VU code, `docs/code/anim.md`). Let u = v mod 2. The sine's magnitude is the parabola u·(2 − u), negative when bit 1 of ⌊v⌋ is set; the cosine is ±√(1 − sin²), negative when bit 1 of ⌊v⌋ + 1 is set. ⌊v⌋ is the hardware's: truncated, then one less for v ≤ 0. **Checked against the game's own blended bone rotations in RAM** (riding snapshot, clip 35 at the instance's time): every bone within 1.3°, mean 0.3°. Two earlier readings were wrong: a linear cosine (mean error 16°, the riders' constant skew) and, before that, a half-circle reading that snapped. The bone's quaternion is `(x, y, z, w) = (t₀, s₀·s₁·t₂, s₀·t₁, s₀·s₁·s₂)`, hyperspherical angles and a unit quaternion by construction. Rest values (1, 1, 1) give the identity. The same convention with the opposite sign of t bends knees and elbows the wrong way, which ruled it out. **An earlier reading flipped only the sine** (`t = 1 − (v mod 2)` throughout). Clips run smoothly through 2 and dip a hair below 0 (curve-fit overshoot), and under that reading each crossing turned the bone by 120–150° in an instant: 750 snaps in 279 of the 497 clips, sampled every 0.1 frame, among them the riding clip's arm. The circle leaves 12 fast turns over 30° in 6 clips. Those are continuous, the encoding being steepest where the cosine nears ±1. The bind-pose and knee checks only used values in [0, 2), where both readings agree. The upper-body fit against the game's RAM (below) predates this fix. Other channels (cache class 7, …) aren't decoded yet.

**Mirroring:** the game can play a clip mirrored. It then permutes and negates rotation components through per-bone tables, and scales translation by the bone's fourth vector. That's what the ±1 vector in the bone record is for.

**Riding poses** (`ssx3-extract rider-stances <extracted> <rider>`): with the skeleton posed by each clip of `basic.afl` (Allegra, 476 clips sampled every second frame), the two foot joints keep a fixed distance (within 5 cm) in 189 clips: those are on the board. Their heights differ in most, because the whole rider and board tilt in carves and tricks. In the calm ones the **left foot leads along model +Y**, so on a board +Y is the nose and the rider faces +X (the toe side of a regular stance), and the feet are 40–60 cm apart with the hips 50–80 cm above them. The hips' translation channel also carries a sideways offset, so the model origin is not between the feet: the viewer stands the feet's midpoint on the board instead. Clip 149 (31 frames) is the stand-in riding pose until clip names are known. `fe.afl` (437 KB) is presumably the front end's.

**In the running game** (PCSX2, PAL 1.0, `docs/tuning/board.md` §3): the rider's joints sit in RAM as a palette of 29 world-space matrices, 64 bytes apart (row-major, translation in the last row; two copies, double-buffered). Entries 0–21 are this skeleton in this order; 22 and 23 are the board, with both feet held rigidly to it 26 cm either side (a 52 cm stance) while the shins stretch, so **the legs are placed by IK**; 24–28 are accessories. Every bone is **0.85** of its length in the file (Zoe; whether the scale is per rider is open). Matching the upper body's pose against every frame of every clip, with that scale, gave the same poor fit (≈18 cm RMS) for riding, crouching, turning and the air, although the palettes differ: the game probably blends or layers clips, or our quaternion convention differs from the game's in a way the bind-pose checks didn't catch. Clip-to-state mapping stays open.

**Outfits and boards:** a rider has several variants per body slot (`TopA`–`TopE`, `HeadA`–`HeadS`, …) plus add-ons (`HeadBolt…`, `TopBolt…`, hair, backpacks, `Tshirt`). Which ones make the default outfit is in `BOLTPS2.DAT` (§8): Moby's is `TopA` (bare arms) plus `Tshirt`, brought along by a link. A slot the outfit leaves empty falls back to the first variant with at least 50 vertices at its highest detail (Mac's `TopA` is a 3-vertex placeholder holding only the skeleton). Boards are `board_BoardFlexA`–`P` (file id 2, 192 × 46 cm along X, every vertex weighted to `board_childg`) with `board_BindingsA`–`P` (file id 1, bones `board_rootg` and `board_childg`); a rider's board graphics are `{rider}_bord_aNN` in their texture archive. Their alpha (0–99 of 255) isn't transparency: probably a reflection mask for `board_enviro.ssh`.

## 7. Open questions

- Clip names: clips are known only by a 32-bit hash. Channels other than the skeleton, mirrored playback, and the table between the pointers and the curve data.
- Which texture variant each outfit uses: the outfit's texture items name it (`moby_Suit_A01_$$$.ssh` for the top, `moby_Suit_$$$_A01.ssh` for the bottom: one file per top/bottom pair), not applied yet.
- Accessory bones (other file ids) aren't wired into the skeleton yet; hair and backpacks are skipped.
- Shadow meshes (type 17) and morph targets aren't decoded.
- Rider lighting: drawn unlit for now.

## 8. Outfits (`BOLTPS2.DAT`)

Parser: `rider::bolt`. Layout from SSX-Library (`BoltHandler.cs`), checked on the retail file; little-endian.

- **Header:** u32 910 (a GameCube file has another value and is big-endian), u32 item count (4,829).
- **Items**, 56 bytes each: u8 character, u8, u8 unlock condition, u8 texture type, i16 item id, i16 parent id, u8 category, u8 buyable (0) or not (255), u8 menu order, u8, i16 weight, i16 cost, u8 file id, three bytes, then eight u32 string offsets: name, four model names (`TopA_H`, `TopA_M`, `TopA_L`, `TopA_Shdw`), the part file (`data/char/mdlps2.big|moby_topa.mpf`), the texture (`data/char/mobytxp.big|moby_Suit_A01_$$$.ssh`), the icon (`i001`); then u32.
- **Links** (7,327), 12 bytes: u8 character, u8 flag, i16 item, u8, u8, i16 second item (−1 for none), u8, u8, i16 item. **Wearing the first (and the second, if set) brings the last:** Moby's "Baggy T-shirt" (46, `moby_topa.mpf`) brings "Tshirt secondary" (48, `moby_tshirt.mpf`); the texture items under a part bring the part.
- **Hand matches** (152), 8 bytes: u32 character, i16 left, i16 right.
- **Default outfits** (88), 8 bytes: u32 character, u16 category, i16 item. Ten characters (0 Moby, 1 Kaori, 2 Arielle, 3 Mac, 4 Zoe, 5 Griff (`grommet`), 6 Elise, 7 Nate (`rocco`), 8 Psymon, 9 Viggo (`deiter`)), with a top and bottom texture (categories 22/44 and 26), head (6), hair (9), boots (27), eyes (32), board (42) and gloves (122).
- **String pool:** u32 length, then NUL-terminated strings. **Offsets are 1-based**; 0 is no string. 9.8 KB follow the pool, not understood.

Items form a tree through the parent ids: category headers (`kT_BoltHeader_Tops`), parts under them, texture items under parts. Head and hands are cutscene parts (`moby_heada_nis.mpf`) with the in-game part as their child (`moby_heada.mpf`). A default outfit is the default items closed over the links; for Moby that's `topa`, `tshirt`, `bottoma`, `bootsa`, `mobyearrings`, the head and hands, and `board_bindingsa` with `board_boardflexa`. The viewer builds riders from it (cutscene parts swapped for the in-game ones, eyes and the right-hand dummy left out), which also brings the hair (Kaori's pigtails, Zoe's mop, Elise's ponytail) the per-slot pick had missed.

## 9. Which clip plays when

Read from the game's code (PLAN.md §5) and its RAM, PAL 1.0 `SLES_516.97`, gp = `0x4A2A70` (set in `entry`). Function names are ours, as renamed in the Ghidra project.

**The chain from a game anim id to a clip:**
- A rider's state code starts an animation by **game anim id**: `anim_play_id(blend, controller, id, flags)` at `0x312610`; a negative blend means the record's default. The rider object keeps its animation controller at +0x784.
- `anim_record(id)` at `0x3112F0` is the static table at `0x446590`, 28 bytes per id: u32 kind, u32, u32, **u32 layer** (2 for the body, 3 for an overlay), **f32 default blend time** (0.23 s mostly, 0.1 s or 0.4 s for some), u32, u32.
- The controller's virtual mapping (`rider_anim_index` at `0x104CF8`) calls `anim_pick_variant(map, id, style)` at `0x311438`. The map at `[gp+0xD24]` gives each id an i16 first variant and an i16 count. Variants are static, 12 bytes each at `0x449560`: u32 anim index, u32 weight, u32 style mask. With one variant it's taken as is; with several, one is drawn at random, weighted, among those whose mask covers the rider's style (from the rider, +0x364 or +0xCD8).
- The anim index picks a **clip key** from the runtime table at `[gp+0xDA4] + 0x1030` (u32 per index; 0x207 entries): `clip << 8 | bank`, with the bank list at `[gp+0xD20]`. In a race bank 0 is `basic.afl` (its clip table in RAM matches clip 0's hash), and 498 of the 519 entries are its clips; 21 are 0xFF (none). `anim_start_clip` at `0x311C28` starts it on the controller.
- The controller holds the playing id per layer at `+layer·4` (`anim_current_id` at `0x3127C8`); 438 means none.

**The player's states** (RAM snapshots `reference/ram/anim/states.*.bin`, Zoe, the rider object at `0x146F460` and its controller at `0x5B6300` in that session):

| State | Layer 2 id | Clip | Frames | Blend in |
|---|---|---|---|---|
| Riding straight | 5 | 35 | 100 | 0.23 s |
| Crouching (charging an ollie) | 245 | 73 | 41 | 0.23 s |
| In the air | 268 | 96 | 19 | 0.1 s |
| Carving (see below) | 5's lean set | 36–39 | 75 | 0.23 s |

**The turning snapshots aren't carves.** They were taken shortly after a jump, and they show id 9 (clip 54, from the 25-frame family 53–56) and id 61 (clip 151, a landing: the AI's id 62 draws from clips 151–153). Played while carving, 54 and 56 look like the run-up to a landing, so 53–56 are probably pre-landing clips. **The carves are the riding loop's lean set.** Each riding loop (ids 5–8: clips 35, 40, 45, 48, about 100 frames) is followed by 75-frame clips, and its record's second word counts them (4 for id 5). In the animation viewer (`ssx3-game --anim <rider>`), clip 36 leans back on the heel edge and 37 harder, while 38 bends over the toe edge and 39 harder. The hashes pair up the same way: 0x06b8f0f3, 0x06bbf0f3, 0x06b8fe73, 0x06bbfe73. The game probably blends them with the riding loop by lean (|rider+0x280|, see `0x131428`), not read yet. The port switches clips by turn rate: 36 or 38 over 0.8 rad/s, 37 or 39 over 1.8.

**Legs:** the joint palette shows the clip played for the hips, spine and arms (shins and upper arms within 3–7° of clip 69 in the riding snapshot). The thighs are re-solved (54–62° off the clip) so both feet sit on the board, and each foot keeps its bind rotation relative to the shin. The palette holds skinning matrices (pose relative to bind, scale 0.85), not joint transforms. The port does the same with two-bone IK (`Rider::plant_feet`), with the feet 26 cm either side of the board's centre. Without it the clip's own leg angles left the body skewed against the board.

Layer 3 holds 415 or 416 (clips 480 and 481, 23 frames each) in every state: an overlay, left for later. An AI rider rode straight on id 6 (clip 40, 100 frames), turned with ids 87 and 75 (clips 178 and 166) and 62, whose three variants are clips 151–153, drawn at random. A state's id comes from code such as `0x131428`, which picks id 0x1C or 0x24 by whether |rider+0x280| exceeds 0.5. The record's kind and second word may say whether a clip loops: not decoded. The port plays riding and carving looped and holds the crouch and the air (`ssx3-game` `ride::clips`), choosing by the board's state and turn rate and crossfading over the blend time.

**The body's tilt (open).** Drawn from the clips with leg IK, riders lean about 20–25° further forward and over the toes than in the game. Against the RAM snapshots, the clip's hips rotation used as-is in the board frame is the closest of the plausible conventions. It's 26–28° off in all three riding snapshots, consistently, giving a model-to-board mount of X → (0.90, 0.20, 0.38), Y → (−0.25, 0.97, 0.07), Z → (−0.35, −0.15, 0.92) in (side, forward, up). Crouch and air are 40–70° off, and differently. Blending the riding loop with its lean clips doesn't close the gap, and the layer-3 overlays are partial-body clips (14 channels), not a hips correction. The snapshots are weak evidence, though. They were taken at the start line with six riders within a few metres; only one rider's palette passes a 0.85-scale check, and it best matches clip 13, not 35; and some palettes' board entry isn't a rotation. The next step is a clean capture: one rider alone (no AI), each state held, and the palette found through the rider object (+0x780, the model) rather than by distance. Or the code that sets the rider's root before skinning.

Still open: the rest of the ids (tricks, grabs, landings, wipeouts, rails) from the state code that plays them, the overlay layer, mirroring, and the record's play mode.

