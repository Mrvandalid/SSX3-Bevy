# EA MIDI sequences (`.eam`, `MIDx`)

The crowd's cheers, falls and anticipation: nine files in `AUDIO.BIG` (`data/audio/Cheer10.eam`–`Cheer30`, `Ahh10`–`Ahh30`, `Anticipation10`–`Anticipation30`, 44–56 bytes each), named by `DATA/CONFIG/CROWD.INF` ([inf.md](inf.md)) and played on the CROWD bank (`Crowd.bnk`, bank 5) by EA's sound library's sequencer. Read from the code (2026-10-09): the play `0x3B9550` and a step `0x3B9000` with its handlers ([sound.md](../code/sound.md), *The sequencer*). Parsed by `ssx3_formats::eam`; played by `ssx3_audio::seq`.

## Layout

A header, then records up to the end record. The play skips `MIDx` (the word `0x7844494D`), or eight bytes when the file starts `MD` (an older header; none on the disc), else nothing.

A record is a wait, a status byte and one or two data bytes:

| Byte | Content |
|---|---|
| 0 | the wait: library ticks (10 ms at the file's tempo) after this record runs before the next is read; 0 runs the next in the same tick |
| 1 | the status: the high nibble what it is, the low one the channel (16) |
| 2 | the first data byte |
| 3 | the second, for `0x8_`, `0x9_`, `0xB_` and `0xE_` only |

The wait belongs to the record it leads: a record runs, then its wait passes. (In a standard MIDI file each event's delta is the wait *before* it; the converter wrote each delta on the event before.) The first record runs on the play's first tick.

| Status | Record | The sequencer |
|---|---|---|
| `0x8_` | note off: key, velocity (ignored) | the channel's first note of that key not yet released gets a note-off: the voice's envelope jumps to its release segment (the region's tag 8), or with none it is keyed off |
| `0x9_` | note on: key, velocity | the channel's program (a slot of the play's bank) plays at the key and velocity, at the channel's volume × the sequence's level / 128, the channel's bend and pan; on channel 9 with a drum bank (the play's last argument, −1 none), that bank's slot by the key, at key 60 |
| `0xB_` | controller: number, value | 7 the channel's volume (to its notes sounding too), 10 its pan (through the pan table, `0x44C190`, an azimuth added to its notes'), 20 a loop's start (the next record), 30 a loop's end (back to the start the value's times more; 127 or more for ever; a count once spent stays spent), the rest nothing |
| `0xC_` | program | the channel's patch |
| `0xE_` | bend: lsb, msb | the channel's bend, (msb × 128 + lsb) >> 7, to its notes (each region's range, tag 0x0A) |
| `0xF_` with `0x2F` | end | once none of the sequence's notes sounds, the sequence stops; until then it is read again each tick |
| anything else | one data byte | nothing (`FF F8` fills long waits: 255 ticks a record) |

The second data byte after the end (`00`, the length byte of a standard file's end event) isn't read. There is no running status: every record has its status byte.

A channel starts at volume 127, bend 64, pan 0 (the middle) and program 0xFF (no patch: a note plays nothing).

## On the disc

Each file sets channel 0's program, its volume (110 or 127) and (cheers, falls) its pan (64), plays one or two notes and holds them 2,000 ticks, 20 s, then ends:

| Files | Program (`Crowd.bnk` slot) | Notes (key/velocity) |
|---|---|---|
| `Ahh10`, `Ahh20`, `Ahh30` (FALL1–3) | 16 | 60/127 (volume 110); 61/127; 60 and 62/127 |
| `Anticipation10`–`30` (ANTICIPATE1–3) | 17 | 59/127; 61/90 then 60/127 three ticks later; 63 and 61/127 |
| `Cheer10`–`30` (TRICK1–3) | 18 | 62/127 (two ticks after the rest); 63/90 then 62/127; 64 and 62/127 |

No file has a bend, a loop or another channel. The samples are shorter than the notes (slot 16 3.1 s, 17 3.9 s, 18 9.4 s at their root keys, none looping), so the notes' releases come after they have ended, and each sequence lasts 20 s whatever is heard: the crowd instance's cue (`+0x18C`, the crowds' camera flashes) lasts as long.
