# Movies (`DATA/MOVIES/*.MPC`)

Fourteen EA chunk files: MPEG-2 video interleaved with EA audio. Read from the game's AV stream (`av_stream_init`, `0x3ADA18`, [loading.md](../code/loading.md), *Movies*) and checked on every file on the disc (`ssx3_formats::movie`, its `disc_movies` test with `SSX3_EXTRACTED`).

## Chunks

The file is a run of chunks, each a 4-byte tag, a little-endian u32 size counting the 8-byte header, then the body. The game keeps two kinds:

| Tag | Kind | Body |
|---|---|---|
| `MPCh` (any tag starting `M`) | video | MPEG-2 video elementary stream bytes, cut anywhere (a chunk need not end on a picture) |
| `SCHl`, `SCCl`, `SCDl`, `SCEl` (type `SC`) | audio | an EA audio stream's blocks ([ea-audio.md](ea-audio.md)): the header, the count, the data blocks and the end |

No other tags occur. The first chunk is video and starts with the sequence header; in a movie with audio the `SCHl` follows it, then video and `SCDl` chunks alternate (`EABIG`: 75 of each). The audio is filtered out when there's no audio decoder (`0x3B4F90`).

## The video

MPEG-2 Main profile, progressive, 4:2:0, **512 × 448**, 1:1 pixels (aspect code 1). The frame rate code is 3 (**25 fps**) in every movie but `EABIG`, whose is 4 (**29.97**): its 75 frames last 2.5 s, as its audio does. FFmpeg's `ea` demuxer reports 25 for all of them. The player stretches the frame over the screen (the screen's size over the frame's, `movie_player_begin`).

## The audio

EA-XA 4-bit ADPCM (v2) at 44,000 Hz, as vgmstream reads the `SC*` chunks once gathered into one stream (`ssx3-extract audio` writes them to a temporary `x.MPC.tmp.asf` and decodes it to `x.MPC.wav`).

| Movie | Channels | Length |
|---|---|---|
| `EABIG` | 2 | 2.5 s |
| `THX` | 2 | 13 s |
| `INTRO`, `INTRO_DJ` | **6** | 207.4 s |
| `MTNALIVE` | 2 | 202.2 s |
| `NFLXSELL`, `NFSXSELL`, `ST3XSELL` | 2 | 77.6, 49.9, 39.2 s |
| `ABC1`, `DBC2`, `EBC3` and their `…WS` copies | none | — |

The intros' six channels by their loudness over the film: 0 and 2 a loud pair, 3 and 4 a quieter pair, 1 the DJ's voice in `INTRO_DJ` (otherwise alike), 5 apart; a 5.1-like layout (left, centre, right, two surrounds, one more). How the game's stream player maps them onto its two speakers isn't read (`docs/deviations.md`, *Movies*). `INTRO` and `INTRO_DJ` are the same size and differ in their audio.

## Who plays them

The boot's `eabig`, `thx`, `intro`/`intro_dj`, the title's attract loop (`intro`), the gallery videos (`intro`, `mtnalive`, from `RWRDPS2.DAT`'s type 6), the bonus material's three trailers (`nfsxsell`, `nflxsell`, `st3xsell`); `ABC1`, `DBC2`, `EBC3` and their widescreen copies sit in records whose user isn't found ([loading.md](../code/loading.md), *Movies*).
