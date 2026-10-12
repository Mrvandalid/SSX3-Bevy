# Shape textures (`SHPS`, `.ssh`)

Decoder: `ssx3_formats::ssh`. Layout from SSX-Library (`EATextureLibrary/OldShapeHandler.cs`); block statistics, swizzle and palette order checked on the retail disc by rendering known images (a colour-bar test chart, course pictures, character icons and suits).

## Contents
1. File header and directory
2. Blocks
3. Pixel formats on this disc
4. Palette order and alpha
5. The 8-bit swizzle

## 1. File header and directory

All little-endian.

| Offset | Size | Meaning |
|---|---|---|
| 0x00 | 4 | `SHPS` (PS2) |
| 0x04 | u32 | file size |
| 0x08 | u32 | image count |
| 0x0C | 4 | version tag, `G357` on this disc |
| 0x10 | 8 × count | per image: 4-char short name, u32 offset of its first block |

Then `Buy ERTS` and zero padding to a 16-byte boundary.

## 2. Blocks

An image is a chain of blocks. Each starts with a 16-byte header:

| Offset | Size | Meaning |
|---|---|---|
| 0 | u8 | block type |
| 1 | u24 | offset to the next block from this one; 0 = last block |
| 4 | u16 | width (for a palette: entry count) |
| 6 | u16 | height |
| 8 | u16 × 2 | centre x, y (in a world texture, x is the mipmap distance: [world.md](world.md) §5) |
| 12 | u16 | flags; `0x2000` = data is in GS memory order (§4, §5) |
| 14 | u16 | unused |

The pixel block comes first, then the palette, then extras. Chains seen on the disc:

| Count | Chain |
|---|---|
| 6,732 | 8-bit (swizzled) → palette → `0x69` → `0x70` name |
| 3,642 | 8-bit (swizzled) → palette → `0x70` name |
| ~140 | 8-bit (linear) → palette → `0x70` / `0x69` |
| 16 | 4-bit (linear) → palette → `0x69` → `0x70` |
| 16 | 32-bit, no palette |
| 2 | RefPack 8-bit (`0x82`) → palette → `0x70` |

- **`0x70`, long name:** the NUL-terminated name starts 4 bytes into the block, inside what would be the header.
- **`0x69`:** always width 0, height 128 and no data. Its meaning is unknown, and the decoder ignores it.

## 3. Pixel formats on this disc

| Type | Format |
|---|---|
| `0x01` | 4-bit indexed, two pixels per byte, low nibble first |
| `0x02` | 8-bit indexed |
| `0x05` | 32-bit RGBA, bytes in R, G, B, A order |
| `0x82` | 8-bit indexed, RefPack-compressed; the block body is a full RefPack stream |
| `0x21` | palette: RGBA, 4 bytes per entry |

Other EA platforms use more types (`0x2A`, `0x32`, `0x60–0x62`, `0x7D`, …); none occur here.

## 4. Palette order and alpha

- **Order:** a palette with flag `0x2000` is stored in the GS's CSM1 layout. Within every 32 entries, entries 8–15 and 16–23 trade places; equivalently, swap bits 3 and 4 of the index. All palettes on this disc have the flag.
- **Alpha:** PS2 alpha runs 0–128 (128 = opaque). If every alpha in a palette (or 32-bit image) is ≤ 128, scale by 255/128; if any is above 128 the data is already 0–255 (some UI icons).
- **Unused alpha:** 1,726 character textures have every palette alpha at 0–2, yet they're opaque in game (suits, boots, boards). The decoder treats those as opaque. The real rule is probably in the material or the GS texture function (RGB-only), and Phase 3 should confirm it.

## 5. The 8-bit swizzle

With flag `0x2000` on an 8-bit block, the texels are in the order the GS stores PSMT8 data uploaded as 32-bit. To read texel (x, y) of a `w`-wide image, take the source byte at `block + column + byte`, where:

- `block = (y & ~15) * w + (x & ~15) * 2`
- `swap = ((y + 2) >> 2 & 1) * 4`
- `row = (((y & ~3) >> 1) + (y & 1)) & 7`
- `column = row * w * 2 + ((x + swap) & 7) * 4`
- `byte = (y >> 1 & 1) + (x >> 2 & 2)`

No 4-bit block on this disc is swizzled.
