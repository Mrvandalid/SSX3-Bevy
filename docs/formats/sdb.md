# The stream index (`WORLDS/BAM.BIG/bam.sdb`)

Which parts of `bam.ssb` make up each of the 49 locations, and where each page of blocks lies, for the world's streaming ([docs/code/loading.md](../code/loading.md)).

Read from the code that walks it (`worldcache_open`, `zones_open` `0x3A8B50`, `zones_view_walk`, `hullpage_tick`) and checked on the disc's file: it parses to its exact length, 32,780 bytes. Parsed by `ssx3_formats::world::sdb::parse`; `ssx3-extract world-pages <bam.ssb> [location]` lists each page with its chunks on disc, its sizes by where the cache puts them, and the instances and patches streamed by it.

| Offset | |
|---|---|
| `+0x00` | u16 version, 0x3800 (`world_sdb_find_locations` checks it); u16 0x0100 |
| `+0x04` | f32 0.8904 (not read by the code found) |
| `+0x08` | u32 location count (49) |
| `+0x0C` | u32 node count (183) |
| `+0x10` | u32 page count (159, one per chunk group of `bam.ssb`) |
| `+0x14` | a pointer slot (set to `+0x50` at load) |
| `+0x18` | 28 × i16: the shared blocks (location 0xFF) by kind: 788 textures (kind 9), 623 lightmaps (kind 10), else 0 |
| `+0x50` | the locations, 0x58 bytes each |
| aligned to 16 | the nodes, 0x60 bytes each |
| then | the pages, 0x44 bytes each |

**Location** (0x58): `+0x00` the name, 16 bytes (`TRANSP`, `A`, `A_ABA1`, `ABA1`, `ASKY` …); `+0x10` its node count; `+0x14` its page count; `+0x18` **its base page** (the last of its pages, which are consecutive); `+0x1C` its root node (an index, made a pointer at load); `+0x20` 28 × i16, its blocks by kind (the counts its block table is sized by). The 49: `TRANSP` (0), the hubs `A` … `E`, the courses (`ABA1`, `ARA1`, `ASS1`, `ABC1`, `BHP1`, `BRA2`, `CBA2`, `CHP2`, `CRA3`, `DBC2`, `DRA4`, `DSS2`, `EBA3`, `EBC3`, `EHP3`, `ERA5`, `ESS3`), the links (`A_ABA1`, `ABC1_A`, `ARA1_B`, …) and the skies `ASKY` … `ESKY`.

**Node** (0x60): `+0x00` the box's min (x, y, z, 1), `+0x10` its max; `+0x20`, `+0x30`, `+0x40` three planes (normal, d): the first bounds child a's side (`p·n + d < 0` inside), the second child b's, the third the split between them (not read by the walk); `+0x50`, `+0x54` children a and b (indices, −1 none; pointers at load); `+0x58` the page of a leaf (index, −1 none; a pointer at load); `+0x5C` 0. A kd-tree split on one axis at a time, the children overlapping by up to ≈10 m. The location's own root box (location 0's) is also kept as the world's bounds (zone manager `+0x220`, `+0x230`).

**Page** (0x44): u16 the block count, u16 its own index, u32 **the offset of its chunk group in `bam.ssb`** (a multiple of 32 KB), u32 its decompressed size (up to 4.9 MB for a base page, 1.05 MB for a leaf), then 28 × u16 its blocks by kind, filled for kinds 0–12 only (a base page's 10–12 blocks of kinds 13–22 aren't in them). The 110 leaf pages hold **only textures and lightmaps** (kinds 9 and 10); the 49 base pages hold everything else (and some textures). On Snow Jam (`ARA1`, location 8): pages 25–32 are its leaves (59–80 blocks each), page 33 its base page (6,875 blocks).

**On disc** (`world-pages`, 2026-10-09): every chunk is 32 KB, so a page's read is its chunk count: Snow Jam's leaves 14–19 chunks, its base page 78; the largest base pages 60–80. Every block of a leaf page is shared (location 0xFF, so from the main heap, not the locations' pools); a base page's are its location's own, but the AI paths (heap). Every instance and patch names a page of its own location (`+0x7E`, `+0x156`), none a negative one: a leaf page, but for `TRANSP`'s two instances and each sky's one, which name their location's base page (those locations have no leaves).
