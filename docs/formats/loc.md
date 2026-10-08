# String tables (`LOCH`, `.loc`)

Parser: `ssx3_formats::loc`. Layout from SSX-Library (`LOC.cs`), checked on all 20 retail tables. All little-endian.

Files are `<group><lang>.LOC`: groups `CMN` (common), `CR`, `FE` (front end), `OV`, `TOS`; languages `AMER` (English), `FREN`, `GRMN`, `SPAN`.

## `LOCH` header (20 bytes)

`LOCH`, u32 header size (20), u32 unknown (0), u32 unknown (1), u32 offset of `LOCL`.

## `LOCT` key table (optional, right after the header)

`LOCT`, u32 header size (16), two u32 unknowns, then `(hash u32, string index u32)` pairs up to `LOCL`. Pairs are sorted by hash. The game finds a string by hashing its identifier and binary-searching this table. The hash is the UI's `name_hash` ([lui.md](lui.md): `kT_OVRCMNReturn` → "Return" in `OVAMER.LOC`, `kT_BTNOptions` → "Options" in `CMNAMER.LOC`), so an identifier the executable names (`kT_…`) finds its string; `Loc::get` looks one up. In a race the strings object holds the common table and the overlays' (`CMN`, `OV`); the front end's locale (`0x228AC0`, `0x195C18`) loads `FE`, `CR` and `TOS` (the file table `0x440D38`).

## `LOCL` strings

`LOCL`, u32 section size, u32 unknown, u32 string count, then `count` u32 offsets (relative to the start of `LOCL`). Each string is UTF-16LE, NUL-terminated.

Extractor output `x.LOC.json`: `{ "strings": [...], "hashes": [["0x0002b7c4", 43], ...] }`. `FEAMER.LOC` has 829 strings and 829 keys.
