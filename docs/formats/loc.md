# String tables (`LOCH`, `.loc`)

Parser: `ssx3_formats::loc`. Layout from SSX-Library (`LOC.cs`), checked on all 20 retail tables. All little-endian.

Files are `<group><lang>.LOC`: groups `CMN` (common), `CR`, `FE` (front end), `OV`, `TOS`; languages `AMER` (English), `FREN`, `GRMN`, `SPAN`.

## `LOCH` header (20 bytes)

`LOCH`, u32 header size (20), u32 unknown (0), u32 unknown (1), u32 offset of `LOCL`.

## `LOCT` key table (optional, right after the header)

`LOCT`, u32 header size (16), two u32 unknowns, then `(hash u32, string index u32)` pairs up to `LOCL`. Pairs are sorted by hash. The game finds a string by hashing its identifier and binary-searching this table. The hash function isn't known, so the identifiers themselves aren't recovered.

## `LOCL` strings

`LOCL`, u32 section size, u32 unknown, u32 string count, then `count` u32 offsets (relative to the start of `LOCL`). Each string is UTF-16LE, NUL-terminated.

Extractor output `x.LOC.json`: `{ "strings": [...], "hashes": [["0x0002b7c4", 43], ...] }`. `FEAMER.LOC` has 829 strings and 829 keys.
