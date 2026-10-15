# The NIS scripts (`DATA/SCRIPTS/SCDAT.BIG`)

The cinematics' files: which exist, when each loads, how one is chosen per situation, and the scripts themselves, as the script engine reads them ([docs/code/loading.md](../code/loading.md), *The script engine*).

| File | When | What |
|---|---|---|
| `scmaster.dat` | at the game's start, whole (`+0x52C`) | u32 the script count (167), then 167 × 12 bytes: u32 **a counter** (0 on disc; the choice prefers the lowest: presumably how often it has played, the increment not found), u32 a hash of its name, u32 its name's offset in `scmasterdbg.dat` |
| `scmasterdbg.dat` | the same (`+0x534`); optional | the names, NUL-terminated: `bcchallenge\…` (29), `race\…` (50), `podium\…` (34), `transport\…` (54) |
| `scdat_main.big` | at each race's setup (slot 0) | the shared scripts (149, 150), an anim bank and a sound bank |
| `scfilter<event>.dat` | at the event's load (async, `+0x538`) | the choice table (below) |
| `scdat_<event>.big` | the same (slot 1) | the event's scripts and sound bank (`sndscdat_ARA1.bnk`) |
| `%08d.big` (167) | when a script is wanted (`scriptengine_load_nis_big` `0x2794F0`, a free slot of 10) | `scrNNNNNNNN.isb`, often `anmNNNNNNNN.afl`, sometimes a `.bnk` |

**The filter file** (`scfilter<event>.dat`, parsed by `scriptengine_filter_loaded` `0x27B3D8`; checked on `scfilterARA1.dat`, 4,116 bytes = 4 + 28 × 8 + 81 × 48): u32 the situation count (28); per situation u32 a record count and u32 the offset of its records; records of 0x30 bytes: u32 the script's index in `scmaster.dat`, then **21 × u16 cast masks** (and 2 bytes pad).

## The scripts (`scrNNNNNNNN.isb`)

Read by the sequences (`seq_init` `0x2742E8`, `seqobj_init` `0x2736E0`, `seqobj_begin` `0x2737D0`, the track kinds' openers; [docs/code/nis.md](../code/nis.md)); parsed by `ssx3_formats::nis::parse_script`, which every one of the 167 parses (`crates/ssx3-race/tests/retail_nis.rs`). Little-endian; times are frames (game ticks).

**The header**: u8 1, u8 **the object count**, u16 the header's size (0x2C on the disc; above 12 an extension follows at `+0x0C`, `0x274960`), u32 a hash, u32 the file's size. **The extension** (0x20 bytes): `+0x00` u8 0 when the script's places and handlers are the race event's location's (`0x27BD98`'s byte; else the engine's own table), `+0x08` **the start transition** (u8 the wipe's kind: 0 and 8 none, 1 a plain colour, 2–6 wipes, 7 another; u8 its colour, 0 black, 1 white; i16 fade in, i16 hold, i16 fade out, frames; `nis_player_start` `0x2760B0`), `+0x10` the end transition (the same; a movie entry's, `0x2776A8`), `+0x18` u32 the script's index in `scmaster.dat`, `+0x1C` the anim bank's id once loaded (written at run time).

**The objects**, from the header's size, one after another: u32 the record's size, u32 1, u32 the offset of its header within the record; **the object's header**: u16 its size, u8 the track count, u8 **the type** (0 manual camera, 1 target camera, 2 subject camera, 3 algorithmic camera, 4 the director, 5 a rider, 7 the cue list; none of 3 or 6 on the disc), u32 **its length in frames** (`seqobj_length` `0x274070`: the script lasts its longest object's, `seq_length` `0x274998`), then the type's own bytes; then the tracks, each u16 its kind, u16 its size and its data. On the disc (by `scmaster.dat` index): 102 manual, 69 target and 87 subject cameras, 167 directors, 447 riders, 136 cue lists; a camera has ten curves (the subject nine), a director one interval track, a rider a clip track, a clip track, an event track and six curves, a cue list three event tracks, a clip track and an interval track.

**The tracks** (data after the kind and size):

| Kind | Opened by | Data | Key |
|---|---|---|---|
| 0 curve | `0x2722E0`, `0x272318` | u32 the key count, keys | u16 the key's size (0x14 or more), u16 its time, f32 a, b, c, d: from its time the value is ((a·t + b)·t + c)·t + d, t the frames since (`0x272298`; d itself at 0) |
| 1 clips | `0x2731D0`, `nis_track_a_open` `0x273258` | u16 the key count, u16 the cache's size, keys | u16 size (0x18 or more), u16 a slot, u16 start, u16 end, u32 a value (a clip, a sound), i32 a time to start at, f32 a rate a frame, u32 a word, then its own bytes (`0x273588`) |
| 2 intervals | `0x272A90`, `0x272B18` | the same | u16 size (0x10 or more), u16 a slot, u16 start, u16 end, u32 a value, u32 a length, then its own bytes (`0x272DE8`) |
| 3 events | `0x272EA8`, `nis_track_b_open` `0x272F30` | the same | u16 size (8 or more), u16 its time, u32 a value, then its own bytes (`0x273140`) |

**The types' own bytes**: a camera's (types 0–2, 0x24 bytes; `0x27BDC0`, `0x27BFD0`, `0x27C1E0`): f32 the near and far planes it asks for (5 and 50,000 on the disc), f32 × 3 a place and f32 × 3 a yaw, pitch and roll (degrees) in its reference's frame, u8 the reference (`nis_reference_frame` `0x279E00`: a rider by role, a podium place, or a mark of the NIS table; 0x19 the start gate), u8 **its number** (which the director's keys name). The director's (4 bytes; `0x27C5B0`): byte 0 nonzero to cut on the music's beat. A rider's (0x20; `0x27C680`): u8 its role in the cast plus 1 (the podium's 1–3 the three placed, the intros' 16–21 every rider), u8 its reference (the intros' 13–18: the rider in role 15–20 itself), u16 the characters it is made for (bit k character k, 0 any), `+0x14` a turn. **The director's keys**: value the camera number, slot 0 or 1, start and end the frames it is cut in, length a blend's or wipe's frames, then the kind (0 a blend, 1–6 wipes, 7 another, 8 a cut) and the wipe's bytes. **The cue list's**: track 0 events whose value is a world script handler's hash (their own word another, for the end), track 1 music events, track 2 audio commands, track 3 clips that are sounds, track 4 intervals (each sets gp+0xA88 while live).

Snow Jam's Quick Play intro: `ra_sgb_var1` and `var2` (89, 96; 2,168 bytes each): six riders (type 5: roles 15–20, every rider, each at its own place), a manual camera (number 2, reference 0x19, turned 180°: its eye 150 cm out, 50 up, its look-at 120 up, both tracking 1,100 cm along the row over the 420 frames), a cue list without keys and a director cutting camera 2 in from 0 to 420; the start transition kind 1, black, 0/0/60. `ra_sgb_static` (73, 436 bytes): a target camera (number 1, looking at 150 across and 200 up from 450 cm, pitch 25°, yaw −45°) and a director cutting it in from 0 to 60.
