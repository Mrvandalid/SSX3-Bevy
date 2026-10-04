# The world (`WORLDS/BAM.BIG`)

Parsers: `ssx3_formats::world` (`ssb`, `patch`, `spline`, `aip`, `texture`, `mesh`) and `ssx3_formats::gs`. Layouts from SSX-Library (`FileHandlers/LevelFiles/SSX3PS2/`) where noted; every offset below was checked on the retail file, and several differ from that source.

## Contents
1. Files and coordinates
2. `bam.ssb`: chunks, groups and blocks
3. Locations
4. Patches (terrain)
5. Textures and lightmaps
6. Splines
7. Race lines and AI lines
8. Open questions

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
| 1 | patches | 30,644 | 13 | sound triggers | 49 |
| 2 | models | 10,644 | 14 | AI paths | 147 |
| 3 | instances | 41,113 | 15 | world painter | 49 |
| 4, 5 | particle models, instances | 141 each | 16 | scripts | 49 |
| 6 | lighting | 1,962 | 17 | camera triggers | 20 |
| 7 | halos | 1,679 | 18 | NIS table | 49 |
| 8 | splines | 2,659 | 20 | audio banks | 98 |
| 9 | textures | 6,203 (1,411 unique with lightmaps) | 21 | radar | 11 |
| 10 | lightmaps | 623 | 22 | avalanche | 49 |
| 11 | vis curtains | 167 | | | |

Kind names come from SSX-Library. Kinds 1, 8, 9, 10 and 14 are parsed so far.

## 3. Locations

The location byte runs 0–48: 49 locations, matching the count in `bam.sdb`. Textures and lightmaps use 255 (shared). The 11 locations with a radar block (6, 8, 11, 16, 24, 30, 32, 35, 42, 45, 48) are the large ones, with 1,270–3,041 patches each. Course codes appear in patch names (`ARA1`, `BRA2`, `CRA3`, `DRA4`, `ERA5` races; `ABA1`, `EBA3` big air; `ASS1`, `DSS2`, `ESS3` slopestyle; `BHP1`, `CHP2`, `EHP3` halfpipe; `ABC1`, `DBC2`, `EBC3` backcountry). Mapping locations to codes is open (§7).

## 4. Patches (terrain)

One 432-byte block per patch (SSX-Library describes 436 bytes; from 0x150 on, everything here sits 4 bytes earlier). Little-endian floats.

| Offset | Content |
|---|---|
| 0x000 | 4 × u32, unknown |
| 0x010 | lightmap rectangle `[x, y, w, h]` in UV units |
| 0x020 | texture UVs at the four corners (4 × 2 floats) |
| 0x040 | 16 coefficients as `(x, y, z, 1)`, **highest power first**: slot `k` holds coefficient `15 − k` |
| 0x140 | bounding sphere: centre, radius |
| 0x150 | 8 bytes: location, resource id, 4 unknown |
| 0x158 | bounding box min, max |
| 0x170 | corners `P(0,0)`, `P(1,0)`, `P(0,1)`, `P(1,1)` |
| 0x1A0 | i16 texture id, i16 lightmap id (−1 = none), then 6 × i16 unknown |

**The surface is a power-basis bicubic**, not Bézier control points: `P(u, v) = Σ c[4i + j] · uⁱ · vʲ`. Evaluating at the corners reproduces the stored corners exactly; the `retail_corners_match` test checks this. Texture UVs interpolate bilinearly between the corner UVs and tile past 0–1.

**Lightmap orientation:** `uv = (x + v·w, y + u·h)`, so `v` runs along the rectangle's width. Measured with `ssx3-extract world-lightmap-fit`: along 5,843 shared patch edges, this orientation differs by 3.3 levels on average, against 25–46 for the other seven.

## 5. Textures and lightmaps

A shape-style block (see [ssh.md](ssh.md)) with a **128-byte header**: the usual 16 bytes (type, u24 next-block offset, width, height, …) and then GS register data. Pixels start at 0x80. An indexed texture has a palette block (`0x21`, entry count at +4) at the next-block offset, with its colours at +0x80.

- **4-bit (most textures):** swizzled as PSMT4 data uploaded as 32-bit. `gs::unswizzle4` emulates GS memory, writing the bytes as PSMCT32 and reading them back as PSMT4, using the GS block and column tables. The 32-bit upload rectangle depends on the size (128×128 → 64×32, 128×64 → 32×32) and is found by checking which one covers exactly the texture's memory. 16×16 is smaller than a GS block, fits no rectangle, and is stored linearly.
- **8-bit:** PSMT8 swizzle as in [ssh.md](ssh.md) §5, with CSM1 palettes.
- **32-bit:** linear RGBA. Lightmaps are all 32-bit (128×128, 64×64, 32×32): atlases of small per-patch tiles.
- **Alpha:** 0–0x80 scales to 0–255.

Sizes run from 16×16 to 256×256, and 32-bit textures can carry mipmaps after the base level.

## 6. Splines

One spline per block: race lines, rails and other paths (2,659). A 48-byte header: u32, bounding box min and max, u32, u32 segment count, then 12 more bytes. Then 144-byte segments: 12 unknown bytes, a float at +0x0C (seemingly the length), then 4 coefficients `(x, y, z, w)` highest power first, so `P(t) = a + b·t + c·t² + d·t³`. The rest of each segment (arc-length fit, bounding box) isn't parsed.

## 7. Race lines and AI lines

Kind 14, three blocks per location. Id 0 holds the location's own paths; ids 1 and 2 (SSX-Library: peak race and show-off) are present for a few locations only and hold longer runs. All 147 blocks parse to their exact length. Little-endian throughout.

- **Header:** u32 `0x69696969`, u32 AI path count.
- **AI paths:** seven u32 (the same in every path seen), then the common path body. A large location has 54–129.
- **Then** u32 race-piece count. Each piece: u32 kind (always 1 so far), two u32, f32 **distance to the finish** (cm), then the common path body.
- **Then** two tables not yet understood: u32 count of 8-byte records, then u32 count of 40-byte records.
- **Common path body:** u32 step count, u32 event count, start point, bounding box (min, max), then the steps and the events. **A step is a unit direction plus a length** (`x, y, z, len`), so point `n` is `start + Σ dirᵢ · lenᵢ`. Every point of the 64 AI paths in location 6 lies inside its path's bounding box. An event is u32 type, u32 value, f32 start and f32 end (distances along the path); types seen include 102, 103, 110, 111 and 300.

**The race line is a small graph of pieces.** Each piece's distance to the finish equals its own length plus the next piece's value, and consecutive pieces join within 25 cm. The last pieces can be alternatives (location 6 ends in two, both finishing 22 m before their end). Race length per location is the largest distance to the finish: 2.6–4.5 km for the 11 large locations (the courses), 0.3–0.5 km for the small ones.

## 8. Open questions

- **Lightmap channels** aren't RGB. R and G carry the same sun shadows (R ≈ 1.25 G), B is a sparse mask, and A a soft ambient term. The viewer uses the mean of R and A as grey light, which is a stand-in. The real combination is in the renderer: compare with PCSX2, or read that one function in Ghidra.
- **Location names:** `bam.sdb` holds 49 location records, but the 88-byte layout from SSX-Library gives garbage names on this disc. `bam.psm` holds 89,676 names (patches, models, splines) in an order that doesn't follow the patch blocks; `bam.phm` probably holds their hashes.
- **Not yet parsed:** models (kind 2), instances (3), collision (12), materials (0). In the paths: the two trailing tables, the event types, and what ids 1 and 2 are for. The 2,659 splines of kind 8 are not race lines; probably rails and other paths.
