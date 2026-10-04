# BIG archives (`BIGF`)

Parser: `ssx3_formats::big`. Source: EA's BIG family as described in SSX-Library (`Internal/BIG/BIGF4.cs`), checked against all 31 archives on the retail disc.

## Header (16 bytes)

| Offset | Size | Meaning |
|---|---|---|
| 0x00 | 4 | `BIGF` (`BIG4` exists in other EA games; not on this disc) |
| 0x04 | u32 **LE** | archive size in bytes |
| 0x08 | u32 BE | member count |
| 0x0C | u32 BE | header size: bytes up to the end of the member list |

## Member list

`count` records straight after the header: u32 BE offset (from the archive start), u32 BE size, then a NUL-terminated name. Names use `\` or `/` and are sometimes full paths (`data\audio\Alleyway_1.bnk`), sometimes bare (`arielle_icon_000.ssh`). Data starts at the next 128-byte boundary after the header size.

## Quirks seen on the retail disc

- **Size endianness:** `MISSIONS/PLAYBACK.BIG` (16 bytes, no members) stores the archive size big-endian; every other archive stores it little-endian. The parser takes the smaller reading that still covers the header and every member.
- **Compression:** a member whose data starts with a RefPack header (`10 FB`) is compressed ([refpack.md](refpack.md)). On this disc that's every member of the character texture archives (`CHAR/*TXP.BIG`) and `ANM.BIG`; everything else is stored raw.
- **Nesting:** members can be archives themselves (`SCRIPTS/SCDAT.BIG` holds 187 `BIGF`s; `RWRDPS2.BIG` and `MUSIC2.BIG` hold some). Detect by magic, not by extension: nested archives keep names like `*.ssh`.
- **Placeholder members:** `RWRDPS2.BIG`, `MUSIC.BIG` and `MUSIC2.BIG` list members named `*.ssh`, `*.mpf` or `*.bnk` with size 0 and offset 0. They aren't files, and the extractor skips them.
