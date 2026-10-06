# The NIS scripts (`DATA/SCRIPTS/SCDAT.BIG`)

The cinematics' files: which exist, when each loads, how one is chosen per situation, and the script header, as the script engine reads them ([docs/code/loading.md](../code/loading.md), *The script engine*).

| File | When | What |
|---|---|---|
| `scmaster.dat` | at the game's start, whole (`+0x52C`) | u32 the script count (167), then 167 × 12 bytes: u32 **a counter** (0 on disc; the choice prefers the lowest: presumably how often it has played, the increment not found), u32 a hash of its name, u32 its name's offset in `scmasterdbg.dat` |
| `scmasterdbg.dat` | the same (`+0x534`); optional | the names, NUL-terminated: `bcchallenge\…` (29), `race\…` (50), `podium\…` (34), `transport\…` (54) |
| `scdat_main.big` | at each race's setup (slot 0) | the shared scripts (149, 150), an anim bank and a sound bank |
| `scfilter<event>.dat` | at the event's load (async, `+0x538`) | the choice table (below) |
| `scdat_<event>.big` | the same (slot 1) | the event's scripts and sound bank (`sndscdat_ARA1.bnk`) |
| `%08d.big` (167) | when a script is wanted (`scriptengine_load_nis_big` `0x2794F0`, a free slot of 10) | `scrNNNNNNNN.isb`, often `anmNNNNNNNN.afl`, sometimes a `.bnk` |

**The filter file** (`scfilter<event>.dat`, parsed by `scriptengine_filter_loaded` `0x27B3D8`; checked on `scfilterARA1.dat`, 4,116 bytes = 4 + 28 × 8 + 81 × 48): u32 the situation count (28); per situation u32 a record count and u32 the offset of its records; records of 0x30 bytes: u32 the script's index in `scmaster.dat`, then **21 × u16 cast masks** (and 2 bytes pad).

**The `.isb` header** (accessors `0x274938`–`0x274A30`; partly read): u8, u8 the track count, u16 the header's size (a header of 13 bytes or more has an extension at `+0x0C`), u32 a hash, u32 the file's size (1,824 for script 0); tracks of 0x3C bytes. The length in frames is ⌈(the longest track's end − `+0x28`) / `+0x24`⌉. Four track kinds (vtables `0x481260`, `0x4812B8`, `0x481318`, `0x481378`: ten methods each) read keys of 8 or 0x24 bytes into caches (`nis_track_a_open` `0x273258`, `nis_track_b_open` `0x272F30`); not read further.
