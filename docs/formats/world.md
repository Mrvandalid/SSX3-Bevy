# The world (`WORLDS/BAM.BIG`)

Parsers: `ssx3_formats::world` (`ssb`, `patch`, `spline`, `aip`, `model`, `texture`, `mesh`) and `ssx3_formats::gs`. Layouts from SSX-Library (`FileHandlers/LevelFiles/SSX3PS2/`) where noted; every offset below was checked on the retail file, and several differ from that source.

## Contents
1. Files and coordinates
2. `bam.ssb`: chunks, groups and blocks
3. Locations
4. Patches (terrain)
5. Textures and lightmaps
6. Splines
7. Race lines and AI lines
8. Models, instances and materials
9. Collision (kind 12)
10. Open questions

## 1. Files and coordinates

`BAM.BIG` holds one world for the whole mountain: `bam.ssb` (104 MB of streamed content), `bam.psm` (names), `bam.phm` (hashes, presumably), `bam.sdb` (stream index) and `serial.txt`.

Units are centimetres and **Z is up**: the mean terrain normal is (0.004, 0.013, 0.58). The terrain spans about 6 × 14 km horizontally and 6 km vertically. The viewer maps game `(x, y, z)` to Bevy `(x, z, −y) / 100`.

## 2. `bam.ssb`: chunks, groups and blocks

- **Chunks:** 3,328 chunks of exactly 32 KB, each a 4-byte tag, a u32 LE size (32768, header included) and one RefPack stream. `CBXS` continues a group and `CEND` ends it: 159 groups.
- **Blocks:** a decompressed group is a run of blocks with an 8-byte header: u8 kind, u24 LE payload size, u8 location ("track"), u24 LE resource id. Every group parses to its exact length (154.5 MB in all).
- **Repeats:** later groups repeat blocks (same kind, location and id) for streaming. Keep the first copy.

| Kind | Content | Blocks | Kind | Content | Blocks |
|---|---|---|---|---|---|
| 0 | materials | 2,575 | 12 | collision | 4,616 |
| 1 | patches | 30,644 | 13 | sound triggers ([worldpainter.md](../code/worldpainter.md)) | 49 |
| 2 | models | 10,644 | 14 | AI paths | 147 |
| 3 | instances | 41,113 | 15 | world painter ([worldpainter.md](../code/worldpainter.md)) | 49 |
| 4, 5 | particle models, instances | 141 each | 16 | scripts | 49 |
| 6 | lighting | 1,962 | 17 | camera triggers ([camera.md](../code/camera.md)) | 20 |
| 7 | halos | 1,679 | 18 | NIS table | 49 |
| 8 | splines | 2,659 | 20 | audio banks | 98 |
| 9 | textures | 6,203 (1,411 unique with lightmaps) | 21 | radar | 11 |
| 10 | lightmaps | 623 | 22 | avalanche | 49 |
| 11 | vis curtains | 167 | | | |

Kind names come from SSX-Library. Kinds 0, 1, 2, 3, 6 (the lights, §8), 7 (the halos, §8), 8, 9, 10, 12, 14, 16 (the world scripts: [scripts.md](../code/scripts.md)), 17 and 22 are parsed so far. Kinds 13 (the sound triggers: spheres and ellipsoids around instances, their volume curves, the parts' impact sounds) and 15 (the WorldPainter: 14 layers of 2D quadtrees of settings, music to danger) are laid out from the code that reads them in [worldpainter.md](../code/worldpainter.md), not yet parsed.

**Kind 21, the radar** (one per race location: 6, 8, 11, 16, 24, 30, 32, 35, 42, 45, 48; 4–7.5 KB): the line the HUD's progress bar measures along (`radar_load`, `0x210618`; `docs/code/ui.md`, *The progress bar*). Five words: the node count (200–372), the nodes' offset (0x14), the checkpoint count, the checkpoints' offset, the line's length (a float, cm: 2.0–3.9 km, the last node's distance). A node is five floats: the unit normal in x and y (the direction to the next node turned a quarter to the left, so a point's offset from the node dotted with it is its side, left positive), the node's point in x and y, its distance along the line. A checkpoint is a u32 kind and a float distance: kind 0 the start at 0, 2 the finish at the length, and on 11, 35 and 48 (the three-heat courses) two of kind 1 between. Parsed: `ssx3_formats::world::radar`.

**Kind 22, the slides' paths** (one per location, empty but on 6, 30, 32, 41, 42, 45 and 48: 6–88 KB): the paths the avalanches, rockslides and crumbling lips follow, computed ahead of time (the game's own precompute, `slides_precompute_all`, runs only behind a debug flag and writes a `.sav` file the disc doesn't have). The game hands the block over at load (`slides_set_data` `0x2D9CE0`, from the block loader at `0x3AAFAC`): u32 magic `0x02BEEF00`, u32 the length that follows. The layout follows the location's slide groups as its scripts build them (native 93; `docs/code/scripts.md`, *Slides*), the newest group first and each group's newest member first. Per member, a 16-byte head (+4: its start, three floats, its instance's place) and one 10-byte record per tick, ⌊length × 30⌋ of them (the length from the script). A record has bytes 0–2, a step (signed, × 2 cm); 3–5, a colour (/ 128); 6–8, an axis (signed); 9, a turn about it (× 120° / 255). Per group, u16 a count of 8-byte events and u16 a count of 4-byte ones, then the events: the 8-byte ones are dropped (their count cleared), the 4-byte ones u16 a piece and u16 a tick (a sound there). All seven blocks bind to their groups byte for byte (`avalanches_slide_down_and_end`).

## 3. Locations

**Name tables** (`ssx3_formats::world::names`): `bam.psm` and `bam.phm` both start with two floats and a u32 list count (5), then hold the same five lists in the same order: patches (30,644), instances (41,113), models (10,644), splines (2,659) and collision (4,616). A `.psm` list is u32, u32 count, NUL-terminated names, padded to 4 bytes; a `.phm` list is u32, u32 count, then 16-byte entries (u32 hash?, u32, u8 location, u24 resource id, u32). Entry `i` gives the block of name `i`. Layout from SSX-Library, checked: the `.phm` parses to its exact length.

The location byte runs 0–48: 49 locations, matching the count in `bam.sdb`. Textures and lightmaps use 255 (shared). The 11 locations with a radar block (6, 8, 11, 16, 24, 30, 32, 35, 42, 45, 48) are the large ones, with 1,270–3,041 patches each. Course codes appear in patch names (`ARA1`, `BRA2`, `CRA3`, `DRA4`, `ERA5` races; `ABA1`, `EBA3` big air; `ASS1`, `DSS2`, `ESS3` slopestyle; `BHP1`, `CHP2`, `EHP3` halfpipe; `ABC1`, `DBC2`, `EBC3` backcountry). Mapping locations to codes is open (§7).

## 4. Patches (terrain)

One 432-byte block per patch (SSX-Library describes 436 bytes; from 0x150 on, everything here sits 4 bytes earlier). Little-endian floats.

| Offset | Content |
|---|---|
| 0x000 | 4 × u32. Word 0 takes one value per location; word 1 is the same in every patch; word 2's low half is probably the **surface type** (13 values seen: 0, 2, 3 and 13 are mostly the main snow texture; 7 and 18 are steep, mean normal Z 0.2, with tree-line backdrop textures; 8 is near vertical, mean normal Z −0.06) and its high half flags (1, 3, 9 or 0xB; the game reads them at the patch's `+0x0A`, the record being used in place: bit 1 sends a rider on it back to its path, riding or landing; bit 3 lets the air turn the rider toward a landing on the patch, `docs/code/physics.md` step 4; seen 1 × 1,513, 3 × 1,017, 8 × 35, 9 × 24,626, 10 × 37, 11 × 3,220, 17, 25 × 18, 41 × 177); word 3 is unknown. Meanings unconfirmed; survey with `ssx3-extract world-patches` |
| 0x010 | lightmap rectangle `[x, y, w, h]` in UV units |
| 0x020 | texture UVs at the four corners (4 × 2 floats) |
| 0x040 | 16 coefficients as `(x, y, z, 1)`, **highest power first**: slot `k` holds coefficient `15 − k` |
| 0x140 | bounding sphere: centre, radius |
| 0x150 | the id word (u32: the location in the low byte, the resource id above; a pick's tie between two patches goes to the lower, `world_segment_pick`), then 4 unknown bytes |
| 0x158 | bounding box min, max |
| 0x170 | corners `P(0,0)`, `P(1,0)`, `P(0,1)`, `P(1,1)` |
| 0x1A0 | i16 texture id, i16 lightmap id (−1 = none), then 6 × i16 unknown |

**The surface is a power-basis bicubic**, not Bézier control points: `P(u, v) = Σ c[4i + j] · uⁱ · vʲ`. Evaluating at the corners reproduces the stored corners exactly; the `retail_corners_match` test checks this. Texture UVs interpolate bilinearly between the corner UVs and tile past 0–1.

**Lightmap orientation:** `uv = (x + v·w, y + u·h)`, so `v` runs along the rectangle's width. Measured with `ssx3-extract world-lightmap-fit`: along 5,843 shared patch edges, this orientation differs by 3.3 levels on average, against 25–46 for the other seven.

## 5. Textures and lightmaps

A shape-style block (see [ssh.md](ssh.md)) with a **128-byte header**: the usual 16 bytes (type, u24 next-block offset, width, height, …) and then GS register data. Pixels start at 0x80. An indexed texture has a palette block (`0x21`, entry count at +4) at the next-block offset, with its colours at +0x80.

- **4-bit (most textures):** swizzled as PSMT4 data uploaded as 32-bit. `gs::unswizzle4` emulates GS memory, writing the bytes as PSMCT32 and reading them back as PSMT4, using the GS block and column tables. The 32-bit upload rectangle depends on the size (128×128 → 64×32, 128×64 → 32×32) and is found by checking which one covers exactly the texture's memory. 16×16 is smaller than a GS block, fits no rectangle, and is stored linearly.
- **8-bit:** PSMT8 swizzle as in [ssh.md](ssh.md) §5, with CSM1 palettes.
- **32-bit:** linear RGBA. Lightmaps are all 32-bit (128×128, 64×64, 32×32): atlases of small per-patch tiles. **Their channels aren't light colours**: the renderer's second pass takes the lightmap's RGB off the texture and scales by its alpha, pixel = clamp((T − L.rgb) × L.a / 128) ([render.md](../code/render.md), *Terrain lighting*). R and G carry the sun's shadows (R ≈ 1.25 G), so shadows lose red and green and turn blue; B is a sparse mask; A (up to 151) the overall level, 128 leaving the texture as it is.
- **Alpha:** 0–0x80 scales to 0–255. **It isn't always opacity.** 100 of the 331 terrain textures have low alpha all over (60–90% of pixels below 16, none opaque); texture 700 alone covers 1,327 patches. Drawn as opacity, they leave holes in the courses where the game shows solid snow, among them the kickers between the chevron fences below Snow Jam's start, which carry orange markings. The collision always had them. Only one terrain texture (307, on 7 patches) is a real cut-out, with half its pixels opaque. The alpha is the environment pass's mask on the patches that take it (header flags 0x20/0x40: it scales the map's shine, [render.md](../code/render.md), *Terrain: the extra passes*). On the PS2 neither shows: a patch's first pass writes its texture with no blending and no alpha test, so every patch is solid, 307 included ([render.md](../code/render.md), *Terrain lighting*), and the viewer draws terrain the same way; models follow their material's flags (§8).

Sizes run from 16×16 to 256×256. **Mipmaps:** 676 of the 788 textures (none of the lightmaps) carry levels after the first, in all three formats: their count in the top four bits of the header word at +0x0C (1–3 on the disc), each level half the last's size and at least 256 bytes, swizzled as the first is and sharing its palette (`texture::decode` returns them; `world-textures` writes them as `_m1`, `_m2`…; each correlates 0.92–1.00 with the first level halved). The game samples them by depth ([render.md](../code/render.md), *Textures*).

## 6. Splines

One spline per block: race lines, rails and other paths (2,659). A 48-byte header: u32 (an id: index << 8 | location), bounding box min and max, u32 (0: the flags, filled at load from the location's scripts, below), u32 segment count, then a float (about 10.8; the segment list's pointer at load), −1 (the surface type at load) and 0 (`Spline::words`). Then 144-byte segments: 12 unknown bytes, a float at +0x0C (seemingly the length), then 4 coefficients `(x, y, z, w)` highest power first, so `P(t) = a + b·t + c·t² + d·t³`. The rest of each segment (arc-length fit, bounding box) isn't parsed.

**What each spline is comes from the location's scripts** (block kind 16, a word per spline at `+0x54`/`+0x58`; `scripts_block_link`, [scripts.md](../code/scripts.md); `ssx3_formats::world::script::SplineFlags`; survey: `ssx3-extract world-splines <ssb> <location>`). The word's low half is the spline's flags, written to both halves of its `+0x1C` (a RAM dump of a Snow Jam race shows 0x30003 on 160 of location 8's 171 splines): **1 a rail** (the rail queries' mask), **2 a stall spot** (the handplants'), 4 a rail whose drift pushes twice as hard (no spline has it). The high half is its surface type, to `+0x28`: a rider's `Rider+0x438` while on it (on location 8, 9 and 10, which the traces show on every grinding tick). Of the 2,659: flags 3 2,297 times (surface 4, 7, 9, 10 or 0), 1 96, 2 146, 0 120 (the paths for animated things: `dragonpath`, `osprey`, `ravenspline`, `rocketPath`). The names (`.psm`, §3) don't tell them apart: `spline_ARA1_non_plantable_rails` are flag 1 alone, the half-pipes' `top_curve` lips and `treelog`, `car` and `branch` splines are rails (227 the names would miss), the 35 `railhand` splines stall spots only, and the teeter logs' `logbreakteeteranim` splines rails. On location 8 (course code `ARA1`) the 156 rails mostly sit 6–50 cm above the ground or the rail's own collision hull and never inside solid geometry, so the spline is the grind line itself; some event rails and logs are up to 2.6 m up, and a few event rails hang 9–17 m above the terrain.

## 7. Race lines and AI lines

Kind 14, three blocks per location. Id 0 holds the location's own paths; ids 1 and 2 (SSX-Library: peak race and show-off) are present for a few locations only and hold longer runs. All 147 blocks parse to their exact length. Little-endian throughout.

- **Header:** u32 `0x69696969`, u32 AI path count.
- **AI paths:** header items (`path_read`: u32 count, then each u32 id, u32 size and its data; every path has two of 4 bytes), then the common path body. Item 100 is the flags word the AI's preference reads (`docs/code/ai.md`; 46 on most, also 32–44 and a few with high bits set), item 101 whether the path is open (1, or 0 on a few). A large location has 54–129.
- **Then** u32 race-piece count. Each piece: u32 kind (always 1 so far), two u32, f32 **distance to the finish** (cm), then the common path body.
- **Then** two tables: u32 count of 8-byte records (six per block, nearly all zero; a few hold a float and a small integer, 60–90), then u32 count of 40-byte **markers**: u32 index, u32 kind, position, unit direction, u32, u32 race-piece index. **Kind 0 are the six start slots**: on Snow Jam (location 8) they sit around (−131,879, 13,856, −228,771), facing the course, on piece 3; the game put the player in slot 0, and the fifth word is a permutation of 0–5 (grid order, perhaps). **Kind 1 are checkpoints** along the race with the race's direction; index 0 lies at the finish. Their fifth word (2–113) isn't understood.
- **Common path body:** u32 step count, u32 event count, start point, bounding box (min, max), then the steps and the events. **A step is a direction plus a length** (`x, y, z, len`), so point `n` is `start + Σ dirᵢ · lenᵢ`; the direction is unit in x and y (z is the rise per unit run) and the length horizontal, so distances along a path are measured in the ground plane. Every point of the 64 AI paths in location 6 lies inside its path's bounding box. An event is u32 type, u32 value, f32 start and f32 end (distances along the path); types seen include 102, 103, 110, 111 and 300 on AI paths. On race pieces, **type 0 marks the finish line** (on Snow Jam's last piece, 194 m in: its distance to the finish; the game reads it as type 1, `path_read_event` in [ai.md](../code/ai.md)), and type 18 (values 0, 1) appears mid-course. Of the 48 locations' race-piece sets, 17 have a finish event, always on the last piece at its distance to the finish (5, 6, 8, 11, 15, 16, 22, 23, 24, 30, 32, 35, 41, 42, 44, 45, 48); the trick and challenge spots have none.

**The race line is a small graph of pieces.** The race starts on the start slots' piece (piece 3 on Snow Jam, confirmed in PCSX2: the riders start where it begins); the pieces before it, ≈530 m on Snow Jam, are a lead-in. Each piece's distance to the finish equals its own length plus the next piece's value, and each piece starts near where the previous one ends: within 25 cm for some, but up to 5.5 m apart in location 8. The last pieces can be alternatives (location 6 ends in two, both finishing 22 m before their end). Race length per location is the largest distance to the finish: 2.6–4.5 km for the 11 large locations (the courses), 0.3–0.5 km for the small ones.

## 8. Models, instances and materials

The props, rocks, cliffs, trees, signs, rails and jumps around the courses. Instances (kind 3) place models (kind 2), a model's meshes name materials (kind 0), and a material names a texture. All 10,644 models parse, all 41,113 instances name an existing model, and every material reference resolves; the `retail_models_resolve` test checks this. Offsets below differ from SSX-Library in several places.

**Instance** (172 bytes plus a tail): 0x10 a 4×4 float matrix, row-major with the translation in the last row (`p' = p · M`); 0x50 bounding sphere; 0x60 bounding box (world space, min then max: what it collides by (the world's queries test an instance with flag 0x20 by it before its parts) and what its environment maps face the camera from; 1,046 of the 1,258 environment-mapped instances' centres within 2 cm of their placed model's extent's, `world-env`); 0x78 its own id (u8 location, u24 id, then 4 bytes); **0x80 the model's id** (same packing); **0x84 a uniform scale**, applied to the model before the matrix (whose rows are a pure rotation): half the instances have one, 0.6 to 1.5, and the instance's box fits the scaled model (`instance_query`, `0x334350`, scales the collision the same way). Sampled instances point to a model other than their own id in 384 of 400 cases, so this is a real reference. **The tail** (from 0xA0, the word at 0x98) holds the instance's own vertex colours: a DMA chain per mesh of its model, then the packets, each an `UNPACK V4-5` of RGBA 5551 colours, one per vertex ([render.md](../code/render.md), *Which VU1 entry draws what*; `model::instance_colours`, checked on every mesh). The renderer draws them in place of lighting, except on lit instances (flag 0x4000 from the scripts).

**Model header:** 0x04 object count, 0x08 object table offset, 0x10 flags (`gfx_draw_model`: 2 the environment map's coordinates from the normals, facing the camera; 8 Z writes off on layer 7; `world::model::model_flag`), 0x14 the length of its objects' animation (s), 0x18 scale (the model's half-extent per axis, cm), 0x24 data base, 0x28 material count, 0x2C material ids (u8 location, u24 id).

**Object** (16 bytes): i32 parent (−1 for root), mesh table offset (0 for none), the offset of its **animation track** (0 for none; 930 objects have one: [scripts.md](../code/scripts.md), *Model object animation*), matrix offset (−1 for identity; same matrix layout as instances).

**Mesh table:** bounding box, a flags word (bit 0, on 3,996 of 12,682 objects: the rider's sphere tree meets the object's collision two-sided, [world.md](../code/world.md) *The mesh query*; the other bits 0 in the data), u32 mesh count, offset of an array of pointers. Each points to 8 bytes: i16 material index, i16, u24 offset of the mesh's DMA chain from the data base, u8.

**Mesh data** is a PS2 DMA chain of `ref` tags (id 3, data at data base + address) ending in `ret` (id 6). **Addresses are relative to the model's data base, not the mesh's chain**, and bit 31 of an address (the scratchpad flag) is masked off. Each packet is a VIF code stream. Four UNPACK formats carry the geometry in batches:

| UNPACK | Content |
|---|---|
| V4-32 ×2 | batch header: a GS primitive tag, then strip count (word 4) and vertex count (word 6) |
| V2-8 | strip lengths, one byte each |
| V2-16 | UVs, 4096 = 1.0 |
| V3-16 (first) | positions: value / 32768 × the model's scale |
| V3-16 (second, in the next packet) | normals, value / 32768 |

Strips alternate winding. Long meshes continue across packets without repeating the header. Strip lengths sum to the header's vertex count in every sampled mesh. Packets are padded with `0xDEADBEEF`.

**Material** (20 bytes): i16 texture id; i16 second texture (−1, or on environment-mapped materials the map: world texture 50, 62, 198 or 297; `world::model::material_second_texture`); i16 −1; six zero bytes; u16 at +12 (1, or 0x31 with a second texture); **u16 flags at +14**; i16 −1. The flags were read from the textures they go with (`ssx3-extract world-material-flags`, every material in the world):

| Flags | Materials | Their textures' alpha | Meaning |
|---|---|---|---|
| 0x01 | 1,487 | 1,470 opaque | opaque: alpha ignored |
| 0x03 | 522 | 480 all-or-nothing | **0x02: alpha test** (cut-outs: trees, crowds) |
| 0x07 | 397 | 370 partial | **0x04: alpha blend** (fences, beams, glass) |
| 0x19, 0x1B, 0x1F | 50 | | **0x08, 0x10: the texture clamped** (the renderer's state word; `docs/code/render.md`) |
| 0x21, 0x27, 0x61, 0x79 | 120 | | **0x20: environment map** with the second texture, added; **0x40** weights it by the frame's alpha (`docs/code/render.md`) |

On an environment-mapped material without the alpha bits (0x61, the groomers' bodies) the alpha is the reflection mask, all or nothing, and the surface is solid; drawn as a cut-out, the groomer lost its cab and hull. The viewer takes models' alpha mode from these flags (`world::model::material_flag`) and draws the environment map as the kind-3 program's second pass does ([render.md](../code/render.md), *Models: the environment pass*): only on meshes whose batches take that pass (bit 31 on their geometry addresses, record flags 2 or 4: every environment-mapped mesh on the disc), at coordinates from the normals for models with flag 2 (header `+0x10`, `world::model::model_flag`; all of theirs). Survey a model with `ssx3-extract world-model <ssb> <name>`, its materials with `world-materials <ssb> <textures>`, the environment-mapped meshes with `world-env <ssb>`.

**Hidden helper geometry:** texture 17 is a 16×16 solid orange at about 30% opacity, on 3,178 instances (3,174 use nothing else) named as helpers: `Reset_Plane` (over 1,400 with the variants), `resetvolumes`, `bcvolume`, `fence_collision`, `fenceproxy`, `RaceRideState` (the 68 × 38 × 13 m box around Snow Jam's grid), `impacttrigger`, `startmode_collide`. Texture 137 marks 780 particle and effect emitters and their triggers (`seqpop`, `snowwind`, `seqgush`, `startfireTrig`, a 71 × 67 m vertical plane at Snow Jam's start). The viewer skips meshes with either texture (`world::model::HELPER_TEXTURES`); survey: `ssx3-extract world-helpers <ssb> <texture>`. The game's own rule is the instance's draw flag 1 from its scripts entry (`docs/code/scripts.md`, *Instance flags*), which the viewer follows too (`ssx3_script::world::Runtime::drawn`): it hides the 1,392 triggers, timers, emitters and break pieces with other textures. Bit 16 of the instance word at 0x90 marks trees (1,203 instances of 90 bark and pine models).

**Lights** (kind 6, `ssx3_formats::world::light`; read from the code 2026-10-08: `lightset_add_world_light` `0x38A1F8`, `rtl_light_strength` `0x2F5A58`, `lightman_add_lights` `0x38D7C0`): 1,962 blocks of 0x70 bytes, one light each, every location with at least two (a directional and an ambient one; location 8 has 100 spots and 88 points besides). The first 16 bytes are a header (at load a spot or point light becomes an octree object, type 6 at `+0x08`; `+0x0C` flags: with 0x100 (7 on the disc: six spots and a point on locations 15 and 32, all of negative intensity, −15 to −100) the light is left out of the octree, as is every directional and ambient one, whose boxes hold no coordinates, `0x3AA7A0`); then `+0x10` the type (0 directional, 1 spot, 2 point, 3 ambient: 49, 1,213, 651, 49 on the disc), `+0x14` the intensity (50–4147), `+0x18` the weight it is picked by (0.29–1.0), `+0x1C` the range (cm; 1200 on the directional), `+0x20` the colour (RGB, 0–1), `+0x2C` a spot's direction (unit), `+0x38` the position, `+0x44` and `+0x50` the box the light reaches (min, max; the point's ± its range), `+0x5C` and `+0x60` a spot's inner and outer cone as cosines (0.966/0.819, 0.766, 0.707 on location 8), byte `+0x64` the distance falloff (1 linear, 2 squared, 3 cubed in 100 cm over the distance; 2 on the disc's), byte `+0x65` the power of the cosine inside the inner cone (0, 2, 20); the rest not read. What the riders make of them: [render.md](../code/render.md), *Light sets*.

**Halos** (kind 7, `ssx3_formats::world::halo`; read from the code 2026-10-08: the loader's `0x3AA728`, `lensfx_glow_update` `0x2E2828`, `lensfx_glow_draw` `0x2E2590`): 1,679 blocks of 0x50 bytes, the points the light glows sit on ([effects.md](../code/effects.md), *The sun, glows and lens flares*), on 20 locations (219 on 48, 128 on 8). `+0x08` becomes 8 at load (the octree type); `+0x0C` the kind in bits 4–6 (0x10 a small glow, 861; 0x20 a medium one, 818); `+0x10` an RGB colour (0–1, normalised when drawn); `+0x1C` the position; `+0x28`, `+0x34` a box (the file's ± 50 or ± 100 cm, rebuilt at load as ± the glow's size); `+0x40`, `+0x44` the two views' visibilities at run time (0x21 and a float in the file); `+0x48`, `+0x4C` the same words in every block (0x5553C5, 0x21).

**Cable cars:** `tramlores` and `tramwindy` instances. Some courses have splines of the same name; location 8 has none, and its two cars hang about 9 m under the two `GondolaRail` splines (the cables, 316 m, 5 m apart). In the game a car runs along its cable; the viewer moves each car along the nearest tram or gondola spline of its location, keeping its offset, at a guessed 6 m/s, turning at the ends, neighbouring cars in opposite directions. Speed, pauses and the real path are not measured.

## 9. Collision (kind 12)

Parser: `world::collision`; survey: `ssx3-extract world-collision`. 4,616 blocks, little-endian.

- **Header:** u16 type, u16 mesh count, u32 offset of the first mesh (always 0x10), two u32 offsets of tables that hold only `0xDEADBEEF` padding in the samples seen.
- **Type 1** (4,519 blocks): meshes, **chained**: each mesh's 20-byte header follows the previous mesh's normals. Header: u16 triangle count, u16 vertex count, then offsets (from the mesh header) of the triangles (3 × u8 indices each), bounding boxes (24 bytes each, as many as fit before the vertices; how they split the mesh is unknown), vertices (`x, y, z, 1`) and one normal per triangle (`x, y, z, 0`). Meshes can be empty. 5,059 meshes, 179,474 triangles in all. **Every stored normal points against `(b − a) × (c − a)`**, so the stored normal is the outward one and the winding is clockwise.
- **Type 3** (97 blocks, 300 trees): **sphere trees** (the `SphereTree` hulls), one per model object with geometry (as type 1's meshes). Used by air gates, collectables, crash bags, rockslides and avalanche pieces. The header's word at 4 is where the first tree record starts (0x10); then a 2-word table (`0xDEADBEEF` twice, filled at load) and room for the runtime objects (count × 0x140 bytes, `block + k × 0x140`, `0x3A6838`). A record: `+0x00` the padding after its masks (1–4 bytes, to a word boundary), `+0x04` the masks' packed length, `+0x08` packed (1 in all 300), `+0x0C` the last level N (1 or 4), `+0x10` the root's centre, `+0x1C` the centre of mass, `+0x28` the inertia tensor (3 × 3, row-major), `+0x4C` its inverse, `+0x70` N + 1 levels of 12 bytes (radius, offset, stride 8^k), then the masks; the next record follows the padding. The masks unpack (`spheretree_masks`, `0x32D9F0` → `0x32B0E8`) by a signed count c: −c bytes as they are for c < 0, the next byte c + 1 times for c > 0, 0 the end; one byte per node, (8^(N+1) − 1) / 7 of them (9 or 4,681), the last level's all 0. Node j at level k has child i (bit i of its mask) numbered j + (i + 1) × 8^k, centred at its own centre + corner i × level k + 1's offset (corner i: bit 2 x, bit 1 y, bit 0 z, a clear bit −1); a mask of 0 is a leaf. 33 trees have one level of children and a bare root (a crash bag's, block (5, 17): one sphere 135.9 cm round at (28.4, 17.1, 0), the centre of mass there, inertia 7,384.3 about each axis); 267 have five levels, with 136 to about 400 leaves 1/16 of the root's size. At load each tree becomes a 0x140-byte object: the eight corners turned and scaled at 0x00–0x70, the centre at 0x80, a scale at 0x90, the best depth of a test at 0x94, a table at 0x98 (the record's level count 0x0C, centre 0x14, levels 0x20, data 0x24, masks 0x28 (unpacked into a cache on use), centre of mass 0x2C, inertia 0x38, inverse 0x5C), and an order of the eight children at 0x9C. Tests: a sphere against it (`spheretree_node_test`, `0x32C878`, from the rider's `spheretree_test` `0x3279E0`) and it against a triangle (`spheretree_triangle`, `0x32C540`); `docs/code/world.md`. Parsed: `ssx3_formats::world::collision::SphereTree`.
- **Placement:** a collision block's id is **not** a model or instance id. Its name (list 4 of the name tables) is an instance's name plus `_CollideModel_` and the hull kind (`ProgMesh` 3,415, `ConvexHull` 1,104, `SphereTree` 97); all 4,616 resolve. The vertices are in that instance's model space: 4,505 of the 4,508 non-empty hulls lie within 50 cm of the model's mesh bounds (`retail_models_resolve` checks this), and the instance matrix places them. The game links them through the instance entries of the location's scripts block (kind 16, `+0x0C`; `docs/code/scripts.md`): instances of one model share their hull, so the name gives only one of them (on location 8, 285 of the 1,512 instances with a hull), and the entry's parts say which hull meshes are solid and which only fire a touch event.
- **Not every hull is solid.** Some are trigger volumes lying across the race line: streaming (`…_Load_…`, `…_Unload_…`), race state (`RaceRideState`, `startmode_collide`, `endmode_collide`) and backcountry volumes (`bcvolume`, 85). Others are reset planes (`Reset_Plane`, `reset_plane`, `challenge_reset_plane`, `resetplane`; about 190). Neither the instance (words 0x7C–0xA4), the model's textures (the hidden texture 17 is on 327 of the 372 triggers but also on 629 solid hulls, the invisible fences such as `fencing_collision` and `fenceproxy`) nor the collision block's header tables separate them. The instance entries do (`docs/code/scripts.md`, *Contact*): a part with flag bit 0 is solid, one with only bit 1 fires the instance's event 2 when touched (the backcountry volumes, the reset planes, the trees' foliage), and on location 8 the streaming and race-state volumes belong to no entry. Treating the triggers as solid stopped an autopilot rider 17 times on one course.
- **Tagged parts are ground; the rest are obstacles.** Each part record of an instance entry is 12 bytes: f32 mass (1e30 on most solid parts, 0 on 36 entries), f32 bounce (0 seen), u16 flags (bit 0 solid, bit 1 touch), i16 tag (−1 for none). The game's world queries (the ground probe, the body's walls, the landing search, the crash bags) take only tagged parts, the tag their surface; the rider's own contact takes only untagged ones and pushes the rider out of them (`instance_query`'s mode, [scripts.md](../code/scripts.md)). Of the colliding instances' parts, 368 are tagged (tags 0, 2, 4, 7, 9, 10, 11) against 21,175 untagged solid and 17,398 touch-only: the logs, trees, rocks and buildings are obstacles, not ground.
- **Terrain has no collision blocks**: the riding code collides with the patch surfaces themselves, each as a grid of 9 × 9 quads with flat normals, a hit then moved onto the Bézier patch itself for the ground queries (`docs/code/physics.md`, `0x32E468`) (`docs/code/physics.md` step 11; `ssx3_ride::collide::PATCH_CELLS`).

## 10. Open questions

- **Location names:** `bam.sdb` holds 49 location records, but the 88-byte layout from SSX-Library gives garbage names on this disc. `bam.psm` holds 89,676 names (patches, models, splines) in an order that doesn't follow the patch blocks; `bam.phm` probably holds their hashes.
- **An ice block at a gap jump** (location 8, models (8,206) and (8,716), near the Merqury billboard) renders as a 56 × 13 × 44 m box with a notch. The data really is that box (34 vertices, outward normals, ice-wall texture), and the terrain has a hole beside it. Whether the game draws it this way needs a comparison in PCSX2.
- A few tree models render as tall spikes: probably several levels of detail drawn at once, or an object matrix applied wrongly.
- **Not yet parsed:** particles and the rest of the material block. In the paths: the two trailing tables, the event types, and what ids 1 and 2 are for. What the spline surfaces (4, 7, 9, 10) change besides the surface records.
