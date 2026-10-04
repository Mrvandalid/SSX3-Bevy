# Riders (`CHAR/`)

Parser: `ssx3_formats::rider::mpf`. Layout partly from SSX-Library (`FileHandlers/Models/SSX3/SSX3PS2MPF.cs`); the strip, chunk, weight and skeleton rules below were worked out on the retail disc and checked by triangle counts and by rendering.

## Contents
1. Files
2. Part file (`.mpf`)
3. Skeleton
4. Meshes and weights
5. Textures
6. Animation (`.afl`): what is known
7. Open questions

## 1. Files

| File | Content |
|---|---|
| `CHAR/MDLPS2.BIG` | 1,025 part files, `<rider>_<part>.mpf`: `TopA`, `BottomA`, `BootsA`, `HandsA`, `HeadA` and their B/C… variants, add-ons (`HeadBolt…`, `TopBolt…`), accessories (`Backpack`, `Ponytail5`, `Antenna3`…), cutscene versions (`…_NIS`), boards (`board_…`) |
| `CHAR/<RIDER>TXP.BIG` | the rider's textures, `<rider>_<slot>_<variant>.ssh` |
| `CHAR/ANM.BIG` | animation: `basic.afl` (975 KB, 497 clips), `fe.afl` (front end) |
| `CHAR/BOLTPS2.DAT` | store and outfit data (SSX-Library `BoltHandler.cs`); not parsed |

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
| V4-32 | header: GIF tag; then strip count, weight address base, a second base, vertex count; then **one strip length per quadword** |
| V4-16 | UV (4096 = 1.0), weight address, second address |
| V3-16 | normal, ÷ 32768 |
| V3-32 | position, float |

**Triangles:** each strip of length n gives triangles (i−2, i−1, i), alternating winding. Drop triangles with two equal positions (strip joins). With that rule, more than 98% of the non-shadow models on the disc match their stated triangle count exactly; the `retail_triangle_counts_match` test requires it.

**Weights:** chunk k uses weight list k. A vertex's weight record is `list[(address − base) / 4]`, and the record is a list of (i16 percent, u8 bone, u8 file id). **The bone byte is the bone's position in its file's bone list**, not its `id` field: vertices weighted to bone 10 sit at x = +52.8, beside `handleft` (position 10), not `handright` (id 10).

**Morph models** (type 256: hands with 18 morph keys, cutscene faces with 27) store the base shape in the same batches; their morph packets are skipped.

## 5. Textures

A material is a 32-byte record whose first 4 bytes name a **texture slot**: `head`, `suit`, `boot`, `alph`, …. A slot is filled from `<rider>_<slot>_<variant>.ssh` (e.g. `arielle_suit_a01_a01.ssh`), using the image in it whose short name is the slot. The variant naming suggests outfit (`a01`, `b02`, …) and colour (`_a01`…); which variant each outfit uses is presumably in `BOLTPS2.DAT`. The viewer takes the first file per slot.

## 6. Animation (`.afl`): what is known

SSX-Library reads only the header; the keyframe encoding is undocumented. From `basic.afl`:

- **Header (16 bytes):** u8, u8, u16 clip count (497), u32 pointer table offset, u32 data offset, u32.
- **Clip record (20 bytes):** u32 name hash, u32 index into the pointer table (in 8-byte entries), u16 channel count (2–4), u16 kind (1 or 2), u16 frame count (up to 111), u16 second frame count, u16 running index, u16.
- **Pointer table:** 8-byte entries, (u32 offset into the data, u32 descriptor). The descriptor's third byte is the clip's frame count and its first byte a channel type (0 and 7 seen).
- **Channel data:** compressed. A blob covers all bones; clip 0's first channel is 636 bytes for 22 bones × 13 frames. It's made of (u16 value, u16 tag) pairs with tags 0–3 and `0x8050`–`0x8052`, which reads like per-component key counts or bit widths.

## 7. Open questions

- The animation keyframe encoding (§6). Next step: read the game's AFL decoder in Ghidra, as PLAN.md §5 allows for loaders.
- Which texture variant each outfit uses (`BOLTPS2.DAT`).
- Accessory bones (other file ids) aren't wired into the skeleton yet; hair and backpacks are skipped.
- Shadow meshes (type 17) and morph targets aren't decoded.
- Rider lighting: drawn unlit for now.
