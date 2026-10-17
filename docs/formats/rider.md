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

Bone record (80 bytes): name (16), i16 parent file id, i16 parent bone index (−1 for the root), u16 **channel flags** (bit 0 a translation, bit 1 a rotation: 3 for the hips and the board bones, 2 for the rest), i16 **mirror partner** (the bone index whose channels it plays mirrored: left and right swap, the middle bones point at themselves), 4 bytes **mirror table**, u32, position (vec4, cm, relative to the parent), rotation (quaternion **x, y, z, w**), and a fourth vector of ±1 per axis (the mirror's translation scale).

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

**Morph models** (type 256: the in-game hands with 18 morph keys, the cutscene hands with 27, the cutscene faces with 36, the PDA with 1) store the base shape in the same batches. **Morph targets** (read 2026-10-17, `gfx_draw_character` `0x37A150`, `charmodel_fixup` `0x386240`, the kind-6 VU program's pair 75): a morphing group's list item is (chunk offset, morph offset), the second relative to the chunk (the fix-up adds the chunk's address). From there, one block per morph key (the header's u16 at 0x50), each a DMA `ret` tag (its quadword count in the low u16; the next key's block after it) whose packet holds an `UNPACK` V4-8, signed, to TOPS + 0xB5: entry 0's x the count n, then n entries of an offset's x, y, z bytes and in w three times the vertex's index in the chunk's batch (pair 75 adds to the position at TOPS + the strip count + 4 + w). The draw sends each key's weight with 12800.0 to TOPS + 0xB4; pair 75 adds byte ÷ 32768 × weight × 12800 cm to each listed position before pair 115 skins and draws the batch. The draw: no targets unless some key's weight is above 0.01; then key 0's with its weight (0 when negative) and each later key's above 0.01. The PDA's four chunks move 56, 10, 55 and no vertices, all by (−6, −14, −7): its upper half slides 6.5 cm at weight 1. Parsed: `mpf::Mesh::morphs`.

**Shadow meshes** (type 17, the `_Shdw` level; `Model::shadow`): batches of a header as above (`UNPACK V4-32` to TOPS + 0: the GIF tag, then the strip count, 17, —, the vertex count, then the strip lengths) and the positions as `UNPACK V4-32` to TOPS + 9, x, y, z floats with the weight address (17 + 4k) as the integer in w, ending in `MSCAL 4`: the kind-6 program's pair 407 draws them as positions only, in the colour the packet before sets ([render.md](../code/render.md), *Characters*); the same strip rule. They are what the game draws into a rider's shadow texture ([rider.md](../code/rider.md), `rider_shadow`).

## 5. Textures

A material is a 32-byte record whose first 4 bytes name a **texture slot**: `head`, `suit`, `boot`, `alph`, …. A slot is filled from `<rider>_<slot>_<variant>.ssh` (e.g. `arielle_suit_a01_a01.ssh`), using the image in it whose short name is the slot. The files a rider loads are its outfit's texture names (§8); a material takes the image of its slot's name from them (the port's reading: the file's name needn't be the slot's, Brodi's `brodi_body_a01.ssh` holds `suit`).

## 6. Animation (`.afl`)

Decoder: `ssx3_formats::rider::afl`. SSX-Library reads only the header. The keyframe encoding was worked out by reading the game's decoder in Ghidra (the channel lookup at `0x311040`, the decompressor at `0x312dd0`, the sampler at `0x312948` and the blender at `0x30efd8`, all in `SLES_516.97`), as PLAN.md §5 allows for loaders. This is a description of the layout in our own words; no code was copied. All 497 clips of `basic.afl` decode.

**Header (16 bytes):** u8, u8, u16 clip count, u32 pointer table offset, u32 **marker table** offset, **u32 curve data base**.

**Clip (20 bytes):** u32 name hash, u32 first pointer (in 8-byte entries), u16 channel count, u16 **segment count**, u16 frame count, u16 frames per segment, u16 first marker, u16 marker count.

**Markers (4 bytes each):** u16 frame, u16 word: bit 15 set makes it a **sound marker**, its low 15 bits the sound's id (`anim_marker_sounds`, `0x103AA0`, plays it for a local human as the time passes it, [sound.md](../code/sound.md); 0x50–0x52 sound, 0 nothing); other words are plain markers (a small number, often the marker's index). Parsed by `afl::Bank::markers`. In `basic.afl` 72 clips have sound markers: the Ubers (225–274, markers 4–7, 0x50 near the start and 0x51 near the end), the Uber grinds' starts and ends (347–381), the meter's reaction (72, two 0x52), and clip 300 (id 0 only). The game sets bit i of a playing anim as its time passes the clip's i-th marker (`docs/code/anim.md`), and the trick code reads them: in a grab's anims, 0 the hands reach the board, 1 the pose held, 2 safe to land, 3 done (`docs/code/tricks.md`). Method's start anim (clip 166, 29 frames) has them at frames 7, 14, 20 and 21; Ubers have eight.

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

**Mirroring** (riding switch, `docs/code/tricks.md`): the blender plays a clip mirrored by giving each bone its mirror partner's channels, picking its rotation's components by the bone's table (entry k < 4 takes component k of x, y, z, w; k ≥ 4 takes component k − 4 negated; the four results are x, y, z, w), and scaling a translation by the bone's fourth vector. The main skeleton: hips [5, 4, 7, 6] with (1, −1, 1); the spine, neck and head [4, 1, 6, 3]; clavicles [7, 2, 1, 4]; arms, shins and feet [4, 5, 2, 3]; thighs [2, 3, 0, 1]. The board: `board_rootg` [5, 4, 7, 6] with (1, −1, 1), `board_childg` [0, 5, 6, 3] with (−1, 1, 1). The effect is the pose reflected across the plane square to the board's length: the rider looks and leans toward the other end.

**Riding poses** (`ssx3-extract rider-stances <extracted> <rider>`): with the skeleton posed by each clip of `basic.afl` (Allegra, 476 clips sampled every second frame), the two foot joints keep a fixed distance (within 5 cm) in 189 clips: those are on the board. Their heights differ in most, because the whole rider and board tilt in carves and tricks. In the calm ones the **left foot leads along model +Y**, so on a board +Y is the nose and the rider faces +X (the toe side of a regular stance), and the feet are 40–60 cm apart with the hips 50–80 cm above them. The hips' translation channel also carries a sideways offset, so the model origin is not between the feet: the viewer stands the feet's midpoint on the board instead. Clip 149 (31 frames) is the stand-in riding pose until clip names are known. `fe.afl` (437 KB) is presumably the front end's.

**In the running game** (PCSX2, PAL 1.0, `docs/tuning/board.md` §3): the rider's joints sit in RAM as a palette of 29 world-space matrices, 64 bytes apart (row-major, translation in the last row; two copies, double-buffered). Entries 0–21 are this skeleton in this order; 22 and 23 are the board, with both feet held rigidly to it 26 cm either side (a 52 cm stance) while the shins stretch, so **the legs are placed by IK**; 24–28 are accessories. Every bone is **0.85** of its length in the file for Zoe: the scale is the rider's size (`rider_size`, [backend.md](../code/backend.md): the character table's size × 0.01, so 0.94 for Moby, 1.0 for Nate, an outfit's for some outfits), which also scales the spring's lengths and the lean's shift. Matching the upper body's pose against every frame of every clip, with that scale, gave the same poor fit (≈18 cm RMS) for riding, crouching, turning and the air, although the palettes differ: the game probably blends or layers clips, or our quaternion convention differs from the game's in a way the bind-pose checks didn't catch. Clip-to-state mapping stays open.

**Accessories:** parts with bones of their own (hair, antennae, dangles, backpacks, wings: `Ponytail5`, `Mop`, `Backpack7`…) carry a file id other than 0 (`ssx3-extract rider-parts <extracted> <rider>`): Ponytail 15, Pigtails 16, Mop and SplitHair 19, Antenna 20, Trail 21, HeadP–S 22, Elephant 25, Bunny 26, Dangle and HeadO 28, Dreads 29, Wings 32, Backpack 34, Suspenders 36. Each bone hangs off a skeleton bone (parent `(0, 5)`, the head, for the hair) or an earlier bone of its own part, and the part's vertices weigh on both. Clips drive them through a channel whose part byte is the file id, laid out like the board's: per bone, a translation (3 values) if flag bit 0 is set, then a rotation (3) if bit 1 (the hair: rotations only; the backpack: both). Only the flap anims have such channels (clips 476–482 the head's accessories, parts 15–29; 483–489 the middle spine's, 30–34; 490–496 the hips', 36–42; `docs/code/rider.md`, `rider_cloth_flap`); their still clips hold each bone within 4–47° of its bind rotation. Without them the hair keeps its modelled shape.

**Texture variants:** the default outfit's texture items name each material slot's file: the head's and hair's whole (`mac_Head_A01.ssh`, `mac_Alph_A01.ssh`), the suit's from the top and the bottom together (`mac_Suit_A01_$$$.ssh` and `mac_Suit_$$$_A02.ssh` make `mac_suit_a01_a02.ssh`, one file per pair), the boots' from the boots and the gloves likewise (`bolt_texture_name`, §8). Bolt-ons draw with these slots too (Mac's collar, `HeadBoltH3`, is in `suit`). The port loads them as the game does (`ssx3-game`'s `rider::outfit`). Hairstyles are items with their hair parts as children, chosen by the links: Mac's "Bedhead" puts on `mac_dangle.mpf`, Moby's "Medium Dreads" `moby_mop.mpf`, Viggo's hair `deiter_mop.mpf`; without them (the links read as plain additions, before) the bald in-game heads showed their open crowns, which the hair covers.

**Outfits and boards:** a rider has several variants per body slot (`TopA`–`TopE`, `HeadA`–`HeadS`, …) plus add-ons (`HeadBolt…`, `TopBolt…`, hair, backpacks, `Tshirt`). Which ones make the default outfit is in `BOLTPS2.DAT` (§8): Moby's is `TopA` (bare arms) plus `Tshirt`, brought along by a link. Every slot is filled by the outfit's own items (checked on the seventeen riders 0–16, as a new career wears them); some variants are placeholders (Mac's `TopA` has 3 vertices and the skeleton). Boards are `board_BoardFlexA`–`P` (file id 2, 192 × 46 cm along X, every vertex weighted to `board_childg`) with `board_BindingsA`–`P` (file id 1, bones `board_rootg` and `board_childg`); a rider's board graphics are `{rider}_bord_aNN` in their texture archive. Their alpha (0–99 of 255) isn't transparency: probably a reflection mask for `board_enviro.ssh`.

## 7. Open questions

- Clip names: clips are known only by a 32-bit hash. Channels other than the skeleton.
- Rider lighting: drawn unlit for now.

## 8. Outfits (`BOLTPS2.DAT`)

Parser: `rider::bolt`. Layout from SSX-Library (`BoltHandler.cs`), checked on the retail file; little-endian.

- **Header:** u32 910 (a GameCube file has another value and is big-endian), u32 item count (4,829).
- **Items**, 56 bytes each: u8 character, u8, u8 unlock condition, u8 texture type (0xFF none), i16 item id, i16 parent id, u8 category, u8 buyable (0) or not (255) (the shop reads the two as an i16, **the folder** it lists the item in: a header's id, −1 for none, `bolt_items_in_folder`), i16 the place in the shop's lists, i16 **weight** (the equip points, `outfit_points`), i16 **price** (÷ 10: `bolt_unlock` and `charsave_outfit_defaults` take a positive one × 10; 0 owned from a new career, −1 owned and worn from it, 17 items on the disc, Moby's "Sleekers" among them), u8 file id, three bytes, then eight u32 string offsets: name, four model names (`TopA_H`, `TopA_M`, `TopA_L`, `TopA_Shdw`), the part file (`data/char/mdlps2.big|moby_topa.mpf`), the texture (`data/char/mobytxp.big|moby_Suit_A01_$$$.ssh`), the icon (`i001`); then u32 flags. Each character's items are together, characters 0 to 29 in order (the bolt manager keeps each one's first index and count, `+0xA4` and `+0x2C`).
- **Characters 10–29** are the extra riders, each a whole outfit worn over a base character (the race's seat `+0x40`, `rider_override`): 10 Brodi, 11 Eddie, 12 JP, 13 Luther, 14 Marisol, 15 Marty, 16 Seeiah, then the unlockable ones (17 Hiro, 19 Svelte Luther, 20 Stretch, 22 Bunny San, 29 Far East Myth, …; `docs/code/backend.md`). Their 12–16 items are all worn (`rider_outfit_items`): a top and a bottom, head, hands, hair or add-ons, the cutscene parts, the board and its bindings; their part files are their own (`brodi_topa.mpf`, `brodi_boots.mpf`), with one skeleton in the top like the ten's. Their items' texture names list the textures to load, not one per item (Brodi's top names `othertxp.big|brodi_Body_A01.ssh`, his bottom `brodi_Head_A01.ssh`, …): five files in `OTHERTXP.BIG`, `body` (whose image is `suit`), `head`, `boot`, `alph` and `bord`.
- **Texture names** (`bolt_texture_name`, `0x14B988`): an item with a texture kind and a name loads that name; from its first `$` on, each `$` takes the character at the same place in the name of another item of the character that is worn, has the same texture kind and a name (the items in order), where that one isn't a `$`, stopping once no `$` is left before the extension. The top's `mac_Suit_A01_$$$.ssh` with the bottom's `mac_Suit_$$$_A02.ssh` worn loads `mac_Suit_A01_A02.ssh`.
- **Links** (7,327), 12 bytes: u8 character, u8 **on** (1: when the item is put on, 0: taken off), i16 item, u8, u8 **and worn**, i16 second item (−1 for none), u8, u8 **wear**, i16 target. As the game runs them (`outfit_run_links`, `0x151F60`, the item's links for the change found by `bolt_links_for`, `0x14DB40`): if the second item is unset or worn as *and worn* says, the target is put on (*wear* 1) or taken off (0), unless it already is. Moby's "Baggy T-shirt" (46) put on puts on "Tshirt secondary" (48); Mac's "Bedhead" (142) put on puts on his hair (143, `mac_dangle.mpf`) when the hood (53) isn't up, the hair that fits under it (144, `HoodupHair`) when it is; the texture items under a part put the part on. **Putting an item on or off** (`outfit_wear`, `0x151D00`): put on (unless worn), an item whose flags (u32 at +0x34) have bit 0 takes off its worn siblings (and those with bit 3); taken off (if worn, or with bit 3), its children come off; then its links for the change run (taken off unworn, none).
- **Hand matches** (152), 8 bytes: u32 character, i16 left, i16 right.
- **Default outfits** (88), 8 bytes: u32 character, u16 category, i16 item. Ten characters (0 Moby, 1 Kaori, 2 Arielle, 3 Mac, 4 Zoe, 5 Griff (`grommet`), 6 Elise, 7 Nate (`rocco`), 8 Psymon, 9 Viggo (`deiter`)), with a top and bottom texture (categories 22/44 and 26), head (6), hair (9), boots (27), eyes (32), board (42) and gloves (122).
- **String pool:** u32 length, then NUL-terminated strings. **Offsets are 1-based**; 0 is no string. 9.8 KB follow the pool, not understood.

Items form a tree through the parent ids: category headers (`kT_BoltHeader_Tops`), parts under them, texture items under parts. Head and hands are cutscene parts (`moby_heada_nis.mpf`) with the in-game part as their child (`moby_heada.mpf`). A default outfit is the default items closed over the links; for Moby that's `topa`, `tshirt`, `bottoma`, `bootsa`, `mobyearrings`, the head and hands, and `board_bindingsa` with `board_boardflexa`. A new career wears it and the items priced −1 (`charsave_outfit_defaults`, [backend.md](../code/backend.md)). The port builds riders from what the character's record wears (cutscene parts swapped for the in-game ones, eyes and the right-hand dummy left out), which also brings the hair (Kaori's pigtails, Zoe's mop, Elise's ponytail).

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
| Carving | 5, a lean blend | 35–39 | 100, 75 | 0.23 s |
| Skating (slow, steering hard) | 0x16 | 64 | | 0.23 s |
| Braking | 0xB, update kind 6 by the brake | 65, with 66 or 68 | | 0.23 s |
| Stopping (slow, brake ≥ 0.8) | 0xD / 0xC by the brake's side | 67 / 69 | | 0.4 s |

**Carving is anim 5 itself.** Its record's update kind (the second word) is 4, a lean blend of five clips. From hard left to hard right they are 37, 36, 35, 38, 39, two neighbours at a time, weighed by the rider's animation lean `+0x1FC` (`docs/code/anim.md`, *Update kinds*). In a regular stance 36 and 37 lean back on the heel edge and 38 and 39 bend over the toes. The turning snapshots show something else, taken just after a jump: id 9 (update kind 3: clip 54 blended with 55 or 56 by the same lean) and id 61 (clip 151, a landing; the AI's id 62 draws from clips 151–153).

**Legs:** the game holds the feet on the board with a two-bone IK, to targets recorded at setup from clip 35's first frame (`rider_leg_ik`, `docs/code/rider.md`). The port transcribes it (`Rider::plant_feet`).

Layer 3 holds 415 or 416 (clips 480 and 481, 23 frames each) in every state: an overlay, left for later. An AI rider rode straight on id 6 (clip 40, 100 frames), turned with ids 87 and 75 (clips 178 and 166) and 62, whose three variants are clips 151–153, drawn at random. A state's id comes from code such as `0x131428`, which picks id 0x1C or 0x24 by whether |rider+0x280| exceeds 0.5. The record's kind and second word may say whether a clip loops: not decoded. The port plays riding as the lean blend, driven by the lean the race keeps (`ssx3_rider::lean`, transcribed from `state_ride_input`), holds the crouch and the air (`ssx3-game` `ride::clips`), and crossfades over the blend time.

**The body's tilt (solved).** Drawn from the clips, riders leaned 20–25° too far forward and over the toes. The rotation decode was wrong (§6). With the game's decode and its pose pipeline (`rider_pose`, `docs/code/rider.md`), the rider stands on the board as in the game.

Still open: the rest of the ids (tricks, grabs, landings, wipeouts, rails) from the state code that plays them, the overlay layer, mirroring, and the record's play mode.

