# EA audio streams and music (`SCHl`, `BNKl`, `xDFP`)

`ssx3_formats::ea_audio` reads the containers (splits joined streams, reads banks) and `ssx3_formats::ea_codec` decodes the samples (*Codecs*, below), checked sample for sample against vgmstream's WAVs of the whole disc. `ssx3-extract audio` still converts everything with vgmstream for tools and listening.

## Block streams (`SCHl`)

A stream is a run of blocks. Each block has a 4-byte tag and a u32 LE size that counts the 8-byte block header:

| Tag | Block |
|---|---|
| `SCHl` | header: `PT` patch tags (sample rate, channels, codec) |
| `SCCl` | count |
| `SCDl` | sample data, repeated |
| `SCEl` | end |

**Speech files join many streams.** Each `.dat` in `SPEECH.BIG` and the four language archives holds one stream per voice line, back to back, separated by zero padding. That's 410 files and 13,024 lines in all. vgmstream reads only the first stream of a file, and only with an EA extension, so `ssx3-extract extract` writes each stream as `x.dat.NNN.asf`. Their `.hdr` headers index the lines (offsets and attributes, [speech.md](speech.md)), and the speech library picks among them.

## Banks (`BNKl`)

Sound effect banks, with one subsong per sound (EA MicroTalk, 16–22 kHz mono). Found as `.bnk` in `AUDIO.BIG`, `SCRIPTS/SOUNDDBG.BIG` and `AUDIO/*.BNK`, and also under `.mus` names: the 38 music loop banks (`*loops0.mus`, `Peak*_Ovr0.mus`). vgmstream opens a bank only with a bank extension, so `ssx3-extract audio` hard-links those as `x.mus.bnk`.

**Layout** (`ea_audio::Bank`; all 142 banks in `AUDIO.BIG` parse):

| Offset | Content |
|---|---|
| 0x00 | `BNKl` |
| 0x04 | u8 version (5), u8 |
| 0x06 | u16 the slot count |
| 0x08, 0x0C | u32 sizes |
| 0x10 | u32 |
| 0x14 | per slot, a u32 offset to its patch from that word itself; 0 for an empty slot |

A **slot** is what the game asks for (bank, slot; `docs/code/sound.md`). vgmstream numbers only the filled slots, from 1: slot k is subsong (filled slots up to k), so `zBxsfx.bnk`'s slot 54 (the wall hit) is `zBxsfx.bnk.13.wav` (its 124 slots hold 42 sounds).

A **patch** starts `PT` and two bytes, then tags: a tag byte, a length byte and that many bytes of big-endian value; `0xFC` is padding, `0xFD` starts a stream's tags, `0xFE` ends them, `0xFF` ends the patch. Before the first `0xFD` the sound's own values (the region's: *Regions*, below); after it, the stream's:

| Tag | Value |
|---|---|
| 0x82 | channels (1 if absent) |
| 0x84 | sample rate (22,050 if absent) |
| 0x85 | sample count |
| 0x86 | loop start (sample; 0 if absent) |
| 0x87 | loop end, inclusive (present only on loops) |
| 0x88 | the data's offset, from the bank's start |

The samples follow the patches: in `Mtn.bnk` the first at 0x8C0, the header's `+0x08`, with `+0x0C` the samples' size (the two add to the file's); in banks whose `+0x0C` is zero, `+0x08` is mostly the whole file's size (`Alleyway_1.bnk`: 0x72D0, its samples at 0x50, right after its one patch).

### Regions

The library reads a patch as **regions**: the tags up to each `0xFE` (or the `0xFF`), each region from the defaults, its own values and its stream's (`0x3BA610`; [sound.md](../code/sound.md), *The library's voices*). Values are signed by their length. A request plays every region whose ranges take it. Parsed as `ssx3_formats::ea_audio::Region`.

| Tag | Field | Default |
|---|---|---|
| 1, 2 | the velocities it plays for | 0, 127 |
| 3, 4 | the keys it plays for | 0, 127 |
| 6 | its priority for a voice (84 sounds: 85–100) | 0 |
| 7 | the root key: the request's key plays it (key − root) × 100 cents up (84 sounds: 40–72) | 60 |
| 8 | the envelope's release segment, for a MIDI note-off | −1 |
| 9 | the envelope's segments | 1 |
| 0x0A | the bend range (semitones) | 0 |
| 0x0C, 0x0D | the pan (64 the middle; 8 sounds) and its spread | 64, 0 |
| 0x0E, 0x0F | the volume (82 sounds: 40–108) and its spread | 127, 0 |
| 0x10, 0x11 | the fine tune and the pitch's spread (cents; 69 sounds spread 20–600) | 0, 0 |
| 0x19 | the envelope: at the tag's value bytes + its value, a little-endian (time in 10 ms ticks, level) per segment (29 sounds, an attack, decay and sustain, and a release) | 127 for ever |
| 0x1C | the envelope's starting level | 127 |
| 0x1D, 0x1E, 0x1F | a volume table (signed bytes, at the value bytes + the value), its entries, the range of its random first entry | none |
| 0x20, 0x21, 0x22, 0x23 | a pitch table (likewise), its entries, its depth (cents × 64 per step from 64), a random first entry | none |
| 0x80 on | the stream's (above) | |

**Regions on samples of their own.** vgmstream's subsong is a sound's first region only (it reads the patch up to the first `0xFE`: `Mtn.bnk` slot 1's WAV holds the first region's 17,584 samples, not the others' 16,800 and 23,856). In `AUDIO.BIG`, 53 later regions (in 42 sounds) have a stream other than the first region's (`Patch::own_samples`; no region shares the first one's `0x88` with other stream tags). `ssx3-extract audio` decodes each from a copy of its bank cut to that region alone (`Bank::region_bank`: the slot count 1, the one slot's patch at 0x18 = the patch's four bytes, the region's tags as they are, `0xFF`; the header's sizes and the samples untouched) into `x.bnk.<n>.r<k>.wav` (`n` the sound's subsong, `k` the region's place in the patch; the cut bank is written beside it as `x.bnk.<n>.r<k>.tmp.bnk` and deleted). Checked (2026-10-08): cut to its second region (on slot 0's samples), `Mtn.bnk` slot 2 decodes byte for byte as slot 0's WAV, and slot 5's third region as slot 5's own; all 53 WAVs hold their stream's sample count, and the 35 whose stream is another sound's first are byte for byte that sound's WAV.

**Codecs** (by bank): EA MicroTalk 117, EA-XA 17, PS-ADPCM 7, PCM8 1 (the whole disc's: *Codecs*, below). vgmstream's WAVs (`-i`) are one pass without the loop; the port loops from the header's 0x86 to 0x87 + 1. All 202 non-looping sounds match their WAV's length.

## Codecs

Surveyed over every patch and stream header on the disc (2026-10-18; counts are headers: a bank's regions, a file's streams). The codec is the stream tag `0xA0` (`0x80` the header's version); all `PT` headers are platform 5 (PS2).

| Where | Header | Codec | Channels, rate | Count |
|---|---|---|---|---|
| Speech lines (`.dat`, 410 files) | `PT`, version 2, `0xA0` = 10 | EA-XA v1 | mono (8,399) and stereo (4,625, the DJ), 22,050 | 13,024 |
| Music parts (`.mus`) | `PT` v2, 10 | EA-XA v1 | stereo and 6 channels, 32,000 / 44,100 | 11,588 |
| Music parts (`screwup.mus`) | `PT` v2, `0xA0` = 4 | EA MicroTalk (block stream) | stereo, 32,000 | 261 |
| Bank sounds | `PT` v2, 10 | EA-XA v1 | mono, stereo; the loop banks too | 1,714 + 1,704 |
| Bank sounds | `PT` v3, 4 | EA MicroTalk (revision 3) | mono (32 stereo), 16,000–32,000 | 817 |
| Bank sounds | `PT` v3, no `0xA0` | PS-ADPCM (VAG) | mono (20 stereo), 8,000–44,100 | 229 |
| Bank sounds (`zboard.bnk`) | `PT` v3, 9 | signed 8-bit PCM | mono, 16,000 / 22,050 | 27 |
| Movies (`SC*` chunks in 8 `.MPC`) | `GSTR`, no `0xA0` | EA-XA v2 | stereo (6), 6 channels (2: `INTRO`, `INTRO_DJ`), 44,000 | 8 |

How each is laid out and decoded (`ea_codec`; the reference is vgmstream's output, which these match sample for sample, with the exceptions listed below):

- **EA-XA**: 15-byte frames of 28 samples, the frame byte's high nibble picking a coefficient pair (0, 0), (240, 0), (460, −208), (392, −220) /256, the low nibble the shift (+ 8); the high nibble of each data byte first. v1 rounds (+ 0x80 before the >> 8); v2 doesn't, and has raw frames: `0xEE`, two big-endian history samples, 28 big-endian samples (61 bytes). In a bank, each channel's run starts at its data tag (`0x88`, `0x89` …). In a `PT` stream's `SCDl` block: u32 the samples per channel, a u32 offset per channel (from after these words), and each channel's run after 4 bytes (zeros in the first block); the predictor carries over from block to block. A `GSTR` block's words are big-endian and its runs have no such 4 bytes.
- **PS-ADPCM**: 16-byte frames (a shift/filter byte, a flag byte, 14 bytes, low nibble first), the five SPU filters (/64). vgmstream keeps the unclamped sample as the predictor's history (`land.bnk` slots 25 and 29 clip and need it).
- **PCM8**: the data's first 16 bytes are a header of its own (`00 09`, the loop, the length); signed bytes << 8 after it.
- **EA MicroTalk** (the game's decoder: `0x3CD9B8` the frames, `0x3CD3C8` a frame, `0x3CCE00` the excitation, `0x3CD240` the header and state, tables at `0x44E4E8` the 64 reflection coefficients, `0x44E5E8` the two pulse-code tables, `0x44E7E8` the 29 commands): a least-significant-bit-first stream; a header (1 bit, 4 bits the multipulse threshold as 32 − n, 4 bits the first fixed gain 8 (n + 1), 6 bits the gains' ratio 1.04 + n/1000); 432-sample frames of 12 reflection coefficients (interpolated over four 108-sample subframes) and four subframes (pitch lag 8 bits, pitch gain 4 bits × 1/15, fixed gain 6 bits, the excitation: multipulse by the two-model prefix code, or ±2/0 per position), then the 12th-order lattice synthesis. Every sound on the disc is decoded at half bandwidth whatever the header's first bit (32 sounds clear it; only the half-band reading finds their raw samples, below).
  - **In a bank** (revision 3) each frame follows a byte: `0xEE` means raw samples follow the frame (big-endian u16 offset, u16 count, the samples, replacing the frame's from that offset); frames are byte-aligned. A **looped** sound restarts at its loop: the frame holding sample loop − 1 is patched with raw samples up to it, and a new run follows (the header read again, the state reset), its first sample the loop's. A stereo sound's second channel is a run of its own at `0x89`.
  - **In a block stream** (`screwup.mus`) a channel's data in each block is one bit stream after a byte; the header is in the first block only and the state carries on.
  - vgmstream's float arithmetic is matched op for op (read off `vgmstream-cli.exe`'s code): the pitch gain × 0.06666667, the half-band interpolation summed as ((e₋₅ + e₅) c₃ − (e₋₃ c₂ + e₃ c₂)) + (e₋₁ c₁ + e₁ c₁), rounding half away from zero, a value beyond an int's range taken as `i32::MIN` (the x86 cast).

**Where we don't follow vgmstream** (`tests/ea_codec.rs` lists these as known): vgmstream gives a stereo MicroTalk sound (32 in banks, e.g. `MineShaft.bnk`) as its first channel on both sides; we decode both channels. Seven sounds whose loop starts in their first frame (`CaveWind`, `GoGo1`, `GoGo2`, `Gravelpit`, `Heavy winds` ×2, `Port`) differ from vgmstream in their intro (≤ 432 samples before the loop, played once); with a loop in the first frame its raw samples are left out, as vgmstream does (which makes the worlds' location sounds exact). 63 looped sounds differ past their loop's end (never played: the loop takes over).

## Interactive music (`xDFP` maps)

A song is a map (`.mpf`, starting `xDFP`) of segments, plus a data file (`.mus`) holding the segments as `SCHl` streams (EA-XA, 32 kHz). vgmstream opens the map and finds the data file by name. Most segments are stereo, and 210 have six channels (three stereo layers).

- **The pairing is in `CONFIG/MUSIC.INF`:** per song, `PATHDATA` (map), `MUSDATA` (data) and `LOOPDATA` (loop bank). Four maps use a differently named data file (`mxpx.mpf` → `mxpxsong.mus`, `PeakNAmb.mpf` → `PeakN_Strm.mus`). `ssx3-extract audio` writes these pairs to a `.txtm` file in the map's folder, which vgmstream reads.
- **`.mpf` is also the character model extension** (`CHAR/MDLPS2.BIG`). Tell them apart by the `xDFP` magic.

## The map's layout (`xDFP`, from the code)

As EA's PATH engine loads and plays a map (`path_load_map` `0x3D1EA0` and the engine: [docs/code/sound.md](../code/sound.md), *PATH*). as `path_load_map` and the engine read it (little-endian; "×4" offsets count 4-byte words from the file's start; checked with a parser over all 45 maps, which all end exactly at the last table):

| Offset | Content |
|---|---|
| 0x00 | `xDFP`; 0x04 u8 version (4, checked), 0x05 u8 (0) |
| 0x0C | u8 the map byte (the instance id's selector; 0 on the disc) |
| 0x0D, 0x0E, 0x0F | u8 tracks, sections, events |
| 0x10, 0x11 | u8 routers, variables (0 on the disc) |
| 0x12 | u16 nodes |
| 0x20 | u16 × nodes: each node's offset ×4 (instance `+0x38`; the nodes follow, `+0x3C`) |

The nodes, events, routers, tracks and sample table that follow are described in [sound.md](../code/sound.md), *PATH* (*A node*, *The events*, *The routers*, *The tracks*, *The sample table*). Parsed by `ssx3_formats::path_map` (all 45 maps, `SSX3_EXTRACTED` test).

**Tracks and the converted files** (checked over all 45 maps, 2026-10-08): track 0 is the main stream's (slot 0) and its entries are `.mus` ranges; vgmstream numbers exactly those, so entry *i* of track 0 is `<map>.<i + 1>.wav` (go.mpf: 465 entries, 465 WAVs; entry 0 1,777 ms against its WAV's 1,777.75). Track 1, present in the 35 songs with a `LOOPDATA` bank, is the loop stream's (slot 1): each entry is bank << 16 | the first sample of a run in that bank (0 or 4, or 0 and 1 in the ambient songs), whose sounds are `<loops>.mus.bnk.<n>.wav` by the bank's slot numbering. Every slot-0 segment lies in track 0 and every slot-1 segment in track 1.

## Movies (`MPCh`)

`MOVIES/*.MPC` are EA chunk files wrapping MPEG-2 video with an EA audio stream in eight of them: [movie.md](movie.md). `ssx3-extract audio` decodes their audio to `x.MPC.wav` and copies the video unchanged into `x.MPC.mpg`.
