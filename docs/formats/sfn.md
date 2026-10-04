# Bitmap fonts (`FNTS`, `.sfn`)

Parser: `ssx3_formats::sfn`. **Our own reading of the bytes; no community source found.** Verified on the four retail fonts: every glyph rectangle lies inside the atlas, and the atlases render as clean glyph sheets.

| Font | Glyphs | Atlas | Kerning |
|---|---|---|---|
| `FONT`, `DEBUGFNT` | 95 (ASCII 0x20–0x7E) | 128 × 121 | none |
| `HUDFONT` | 95 | 256 × 105 | yes |
| `FEFONT` | 143 (adds Latin-1 accents) | 512 × 221 | yes |

## Header (little-endian)

| Offset | Size | Meaning |
|---|---|---|
| 0x00 | 4 | `FNTS` |
| 0x04 | u32 | file size (8932 in `FONT`, which is 9024 bytes; the other fonts match exactly) |
| 0x08 | u16 | unknown (202 or 304) |
| 0x0A | u16 | glyph count |
| 0x0C | u16 | unknown, always 9 |
| 0x0E | u16 | 1 if the font has kerning, else 0 (inferred) |
| 0x13 | u8 | line height (inferred, not yet checked against glyph sizes: 18, 25 or 34) |
| 0x14 | u32 | glyph table offset (0x20, or 0x80 when extra header data is present) |
| 0x18 | u32 | kerning table offset, 0 if none |
| 0x1C | u32 | atlas block offset |

`FEFONT` has floats between 0x20 and 0x80 (values such as 1.0 and 0.5); `HUDFONT` also has data there, not yet examined. Its meaning is unknown.

## Glyph record (12 bytes)

u16 character code, u8 width, u8 height, u16 x, u16 y (position in the atlas), u8 advance, i8 left offset, i8 top offset, u8 unused. The names of the last three fields are inferred from the values (space: 1×1, advance 5).

## Kerning table

u32 pair count, then 4-byte pairs: u8 left char, u8 0, i8 adjustment, u8 right char (e.g. `A`, −2, `T`).

## Atlas

A shape block ([ssh.md](ssh.md)) of type `0x01` (4-bit, low nibble first, not swizzled). The value is coverage: 0 = empty, 15 = full. `FONT` and `DEBUGFNT` have no palette; `FEFONT` has a 16-entry grey ramp palette and a `0x69` block after it. The extractor writes the atlas as white with alpha = coverage × 17, plus `x.SFN.json` with the metrics.
