# Known and unknown formats (retail PAL, `SLES_516.97`)

Survey done 2026-10-04 against the retail disc. The full file list is [retail-listing.txt](retail-listing.txt) (path and size only).

## Contents
1. Status per format
2. Community sources
3. Audio and video: external tools
4. Findings that differ from the alpha

## 1. Status per format

"Ours" means `ssx3-formats` parses it and `ssx3-extract extract` converts it; each has a spec in this folder.

| Format | Where | Status | Notes |
|---|---|---|---|
| ISO 9660 | the disc | **Ours** ([iso.md](iso.md)) | |
| `BIGF` archive | 31 `.BIG` files, nested inside some | **Ours** ([big.md](big.md)) | All archives are `BIGF`; none are `BIG4`, `C0FB` or "new big" |
| RefPack | inside BIG members and `0x82` texture blocks | **Ours** ([refpack.md](refpack.md)) | |
| HUFF (EA's Huffman codex) | saved replays on the memory card | **Ours** ([huff.md](huff.md)) | |
| `SHPS` texture (`.ssh`) | `CHAR/*TXP.BIG`, `UI`, `TEXTURES`, `FONTS` | **Ours** ([ssh.md](ssh.md)) | 10,558 images decode to PNG |
| `LOCH` strings (`.loc`) | `LOCALE/` | **Ours** ([loc.md](loc.md)) | 20 tables, 4 languages; the `LOCT` keys hashed by the UI's `name_hash` |
| `FNTS` font (`.sfn`) | `FONTS/` | **Ours** ([sfn.md](sfn.md)) | Atlas to PNG, metrics to JSON |
| `.inf`, `.map` | `CONFIG/` | Plain text | INI-style; readable as-is |
| World: `.ssb`, `.psm`, `.phm`, `.sdb` | `WORLDS/BAM.BIG` (one world, 107 MB) | Community-documented | SSX-Library `FileHandlers/LevelFiles/SSX3PS2/`: patches, splines, instances, collision, AIP paths, vis curtains, camera triggers. Phase 2 |
| Rider parts `.mpf` | `CHAR/MDLPS2.BIG` (1,025), `RWRDPS2.BIG` | **Ours** ([rider.md](rider.md)): meshes, skeleton, weights. Shares its extension with music maps; check the magic | SSX-Library `FileHandlers/Models/SSX3/SSX3PS2MPF.cs`. Phase 3 |
| Animation `.afl` | `CHAR/ANM.BIG`, `SCRIPTS/ANIMDBG.BIG` | **Ours** ([rider.md](rider.md) §6): clips, segments, curve kinds, quaternion encoding; worked out from the game's decoder in Ghidra | SSX-Library reads only the header |
| Character DB `BOLTPS2.DAT` | `CHAR/` | **Parsed** ([rider.md](rider.md) §8): items, links, default outfits | SSX-Library `SSX3/BoltHandler.cs` (store and item data) |
| Rewards `RWRDPS2.DAT` | `BE/` | **Ours** ([rewards.md](rewards.md)): nine sections of trophies, medals, collectables, characters and outfits, from the back end's loader | none known |
| Stream index `bam.sdb` | `WORLDS/BAM.BIG` | **Ours** ([sdb.md](sdb.md)): 49 locations, a kd-tree of 183 nodes, 159 pages of `bam.ssb` chunk groups; from the streaming code, checked to the file's length | none known |
| NIS scripts `scmaster.dat`, `scfilter*.dat`, `.isb` | `SCRIPTS/SCDAT.BIG` | **Ours**, partly ([nis.md](nis.md)): the script list and counters, the choice tables per situation, the script header | none known |
| UI `.lui` | `UI/` | **Read from the code** ([lui.md](lui.md)); **ours** for the header, textures and fonts; community-documented too | SSX-Library `SSX3/LUIHandler.cs`; also [SSXModding/threeui](https://github.com/SSXModding/threeui). The HUD takes only its textures; its layout is in the executable (`ssx3_formats::hud_layout`, `docs/code/ui.md`) |
| Configs `MUSIC.INF`, `PLAYLIST.INF`, `MIX.INF`, … | `CONFIG/` | **Ours** ([inf.md](inf.md)); plain text (also SSX-Library `MusicINFHandler.cs`) | `ssx3_formats::inf` |
| `SCDAT.BIG` scripts | `SCRIPTS/` | **Ours** ([nis.md](nis.md)) | 187 nested `BIGF`s plus `scmaster.dat`: the NIS scripts (`scrNNNNNNNN.isb`), their anims and banks; see the NIS row above |
| `IRR.DAT` | `WORLDS/` | **Read from the code** ([render.md](../code/render.md), *Light sets*): 45 named light sets, each the ten RGBA coefficients of the quadratic in the normal that lights models and riders | 7.5 KB; `ssx3_formats::irradiance` |
| WorldPainter (`.ssb` kind 15) | `WORLDS/BAM.BIG` | **Read from the code** ([worldpainter.md](../code/worldpainter.md)): per location a quadtree per setting type naming records; `ssx3_formats::world::painter` reads the layers and the Lighting records | |
| `.adb` / `.adl` | `CONFIG/WATRIG.*` | **Read from the code** ([worldpainter.md](../code/worldpainter.md)): the world triggers' infos (the falloff curves and sounds the kind-13 blocks refer to) | 3.4 KB, big-endian binary, floats |
| Speech `Events.evt`, `.hdr` | `AUDIO/SPEECH.BIG`, `AUDIO/<language>.BIG` | **Read from the code** ([speech.md](speech.md)): the speech library's events, rules and parts; each `.dat`'s lines and their attributes; `ssx3_formats::speech` | |
| `.isb` | `SCRIPTS/SCDAT.BIG` | **Ours** ([nis.md](nis.md), *The scripts*) | The NIS scripts, one per `%08d.big` |
| `.dbl` | `BE/` | `CHARDB.DBL` **read from the code** ([backend.md](../code/backend.md), `chardb_load`): ten 0x88-byte rider records (names, weight, stance, …), read by the port; the other four (`BEHILOC`, `GLOBAL`, `MODECHAL`, `STATDB`, 340–720 bytes) are never loaded | The executable names only `data/be/charDB.dbl` (2026-10-21): the others are leftovers |
| `.eam` | `AUDIO.BIG` | **Ours** ([eam.md](eam.md)): EA's MIDI sequences, from the sound library's sequencer; all 9 parse | The crowd's cheers, falls and anticipation (`CONFIG/CROWD.INF`), on `Crowd.bnk` |
| VU microcode | `SLES_516.97` (VIF `MPG` packets) | **Ours** ([vu.md](vu.md)): a disassembler; 7 VU1 programs | ps2tek's VU and VIF pages |
| EA audio: `SCHl`, `BNKl`, `xDFP` music | `AUDIO/` | **Ours** (containers and codecs, [ea-audio.md](ea-audio.md): `ssx3_formats::ea_codec`) | See §3 |
| Movies: `MPCh` video and `SC*` audio chunks | `MOVIES/` | **Ours** ([movie.md](movie.md)): `ssx3_formats::movie`; the port decodes the MPEG-2 itself (`na_mpeg2_decoder`) and the audio (`ea_codec`) | See §3 |

## 2. Community sources

| Source | Covers | Licence |
|---|---|---|
| [GlitcherOG/SSX-Library](https://github.com/GlitcherOG/SSX-Library) | BIG, RefPack, SSH, LOC, world (SSX 3 PS2), MPF models, AFL, Bolt, LUI, music INF, BNK | GPL-3.0 |
| [GlitcherOG/SSX-Collection-Multitool](https://github.com/GlitcherOG/SSX-Collection-Multitool) | GUI over SSX-Library; level export | GPL-3.0 |
| [SSXModding/SSXTools](https://github.com/SSXModding/SSXTools), [threeui](https://github.com/SSXModding/threeui) | Older libraries; SSX 3 UI | see repos |
| [thisoldcpu/ssxtoolbox](https://github.com/thisoldcpu/ssxtoolbox) | BIG, SSH, RefPack, world geometry (Tricky-era) | see repo |

**How we use GPL sources:** read them to learn a layout, then write the spec here in our own words and implement from the spec. Never copy code from them. A file layout is a fact; a particular implementation of it is not.

## 3. Audio and video: external tools

The game decodes the disc's audio itself (`ssx3_formats::ea_codec`, checked sample for sample against vgmstream's WAVs) and the movies' MPEG-2 (`na_mpeg2_decoder`); vgmstream and ffmpeg write WAVs and `.mpg`s for listening and for those checks only ([ea-audio.md](ea-audio.md)). Installed 2026-10-04: `vgmstream-cli` r2117 at `D:\_Other\Vgmstream\`, and ffmpeg 9.0.2 through winget, on the user PATH.

```bash
VGMSTREAM_CLI="D:/_Other/Vgmstream/vgmstream-cli.exe" cargo run --release -p ssx3-extract -- audio extracted
```

Result on the retail disc (about a minute with 8 jobs, no failures):

| Source | Output | Count |
|---|---|---|
| Speech `.dat`, split into `.asf` at extraction | one WAV per voice line, 22 kHz | 13,024 files, 16.3 h |
| Sound banks (`.bnk`, loop banks under `.mus`) | one WAV per sound | 2,279 files, 0.9 h |
| Music maps (`.mpf` with `xDFP`) | one WAV per segment, 32 kHz | 11,849 files, 6.7 h |
| Movies (`.MPC`) | the audio chunks as one WAV each (vgmstream), and the MPEG-2 video copied into `.mpg` (ffmpeg, for watching outside the port) | 8 WAVs, 14 `.mpg` |

Nothing needed a decoder of our own.

## 4. Findings that differ from the alpha

- Retail has no `.ASF` files; movies are `.MPC` only, and streamed audio is `SCHl` inside `.BIG` archives.
- `WORLDS/` holds one 107 MB archive, `BAM.BIG`: the whole mountain is one world (`bam.ssb`, `.psm`, `.phm`, `.sdb`).
- The rider Allegra is `arielle` in file names; Nate is `rocco`, Viggo is `deiter`, Griff is `grommet`.
