# Speech data: `Events.evt` and `.hdr`

The voice lines are EA's speech-library data ([code/speech.md](../code/speech.md) reads the library, `0x3D5FE8`–`0x3DB520`). `DATA/AUDIO/SPEECH.BIG` holds `data/speech/char/headers.big` (the event database `eventdat/Events.evt` and 294 headers) and the 294 `.dat` files of the riders' and the announcer's lines; each language's `.BIG` (`ENGLISH`, `FRENCH`, `GERMAN`, `SPANISH`) holds `langhead.big` (the same `Events.evt` and 29 headers) and the DJ's and PA's 29 `.dat` files. A `.dat` is its lines' EA streams back to back ([ea-audio.md](ea-audio.md)); `ssx3-extract` writes line `i` as `<name>.dat.<i:03>.asf`. Parsed by `ssx3_formats::speech` (its `SSX3_EXTRACTED` test checks every file). All little-endian unless said.

## `Events.evt` (23,016 bytes, the same in all five archives)

| Offset | |
|---|---|
| `+0x08`, `+0x09` | the key a request's handle must carry (1, 0): `0x3D7B58(a, b, id)` builds the handle `a << 24 | b << 16 | id` |
| `+0x10` | u16 the event count (59) |
| `+0x14`, `+0x16` | u16 100, 500 (not read) |
| `+0x18` | u16 per event: its offset in words |

**An event** (at its offset):

| Offset | |
|---|---|
| `+0x00` | u16 the id (`0x2077`…`0x2145`) |
| `+0x02` | u16 the longest a request may wait, in the library's clock (the 60 Hz timer's count; 0 forever) |
| `+0x04` | u16 the priority |
| `+0x06` | u8 the rule count |
| `+0x07` | low nibble: queries (3 bytes each; none on the disc); high nibble (signed): conditions (3 bytes each) |
| `+0x08` | i8 the most times in a row a channel plays it (0 any) |
| `+0x09` | u8 the chance a request is taken (%) |
| `+0x0A` | flags: 0x04 a request survives a newer one being picked; 0x08 per-rule argument masks; 0x10 a follow-up list; 0x20 a follow-up request (the disc uses 0x04 on twelve events, 0x10 on `0x207E`) |
| `+0x0C` | u16 per rule: its offset in words from the event |
| then | the queries, the conditions (each `[_, argument, _]`: which argument word the rules' masks of that index test), each run padded to 4 |
| then | with flag 0x10, a count byte and, from 2 bytes on, u16 event ids (`0x207E`'s holds 0x004F, which no event has) |

**A rule:**

| Offset | |
|---|---|
| `+0x00` | the weight: (b & 31) × 4^(b >> 5) |
| `+0x01` | the chance it is tried (%) |
| `+0x02`, `+0x03` | a gate on the queries' answers (mask, value; 0 on the disc) |
| `+0x04` | low 2 bits a channel-mode test (0 always); high 6 bits the part count (< 13) |
| `+0x05` | flag words it keeps (0 on the disc) |
| `+0x06` | its mask count (= the event's conditions) |
| `+0x08` | a byte per part: its offset in words from the rule |
| then (padded to 4) | u32 per condition: a mask the condition's argument word must share a bit with (0 passes) |

**A part:**

| Offset | |
|---|---|
| `+0x00` | u16 the header's id |
| `+0x02` | u8 an argument (kinds 1, 2) |
| `+0x03` | kind: 0 the header by id (all on the disc), 1 by id and the argument's low half as its sub-id, 2 the argument as a set of its lines |
| `+0x04` | i8 its column count (< 5) |
| `+0x08` | a source byte per column (read for every header column): 0 or 0xFE any line; 0xFF the value byte names a flag word (bit 7) or a global byte; else the argument whose word must hold the line's attribute bit (the disc's: arguments 1 to 4) |
| `+0x10` | a value byte per column |
| `+0x14` | u32 per column: the attribute values allowed (bit per value) |

The speaker codes the riders' rules test (argument 1) are one bit per character (`0x29EFD8`; [code/speech.md](../code/speech.md)); the DJ's and PA's rules come one per language, naming that language's headers (those of the other languages then missing, so the rule fails).

## A header (`<name>.hdr`)

| Offset | |
|---|---|
| `+0x00` | u16 the id the parts name |
| `+0x02` | u16 a sub-id (0xFFFF none: all on the disc) |
| `+0x04` | low nibble the attribute columns (0–2 on the disc); bit 7 each line plays once (none) |
| `+0x05` | u8 the line count (at most 101) |
| `+0x06` | u8 the history's length (0, or the line count) |
| `+0x07` | offsets count in 256 × (this + 1) bytes (0 on most; 1, 3 or 7 on ten) |
| `+0x08` | u16 the `.dat`'s size in those units |
| `+0x0A` | u16 kind 2's set count (0) |
| `+0x0C` | per line: u16 big-endian its stream's offset in the `.dat` (units; bit 15 would mark a continued entry: none), then its attribute bytes |
| next word | u32 per column: the attribute values the column has (a part reading an argument for this column needs the argument to share a bit) |
| then | the history: a cursor byte and `+0x06` bytes of recent lines, 0xFF when empty (the library writes these in memory) |

Checked against the `.dat`s: every line's offset × unit is where a stream (`SCHl`) starts, the size × unit is the file's, and the line count is the number of streams (the 323 headers of `SPEECH.BIG` and `ENGLISH.BIG`).
