# RefPack (QFS)

Decoder: `ssx3_formats::refpack`. EA's LZ77 variant, documented widely (SSX-Library `Internal/Refpack.cs`, and many EA modding wikis). Verified by decompressing every compressed member on the retail disc to its declared size.

## Header

| Byte | Meaning |
|---|---|
| 0 | flags: `0x10` always; bit 0 (`0x01`) = two sizes present; bit 7 (`0x80`) = sizes are 4 bytes instead of 3 |
| 1 | `0xFB` |
| 2… | decompressed size, big-endian, 3 or 4 bytes. With bit 0 set, a second size follows (the compressed size); sources disagree on which comes first, so the decoder accepts output matching either |

Only `10 FB` occurs on this disc.

## Commands

Each command emits `literals` bytes copied from the input, then copies `length` bytes from `offset` bytes back in the output. Copies may overlap their own output (byte-by-byte).

| First byte | Size | Literals | Length | Offset |
|---|---|---|---|---|
| `0x00–0x7F` | 2 | `b0 & 3` | `((b0 >> 2) & 7) + 3` | `((b0 & 0x60) << 3 \| b1) + 1` |
| `0x80–0xBF` | 3 | `b1 >> 6` | `(b0 & 0x3F) + 4` | `((b1 & 0x3F) << 8 \| b2) + 1` |
| `0xC0–0xDF` | 4 | `b0 & 3` | `((b0 & 0x0C) << 6 \| b3) + 5` | `((b0 & 0x10) << 12 \| b1 << 8 \| b2) + 1` |
| `0xE0–0xFB` | 1 | `(b0 & 0x1F) * 4 + 4` | — | — |
| `0xFC–0xFF` | 1 | `b0 & 3`, then stop | — | — |
