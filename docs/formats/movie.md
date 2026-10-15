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

MPEG-2 Main profile, progressive, 4:2:0, **512 × 448**, 1:1 pixels (aspect code 1). The frame rate code is 3 (**25 fps**) in every movie but `EABIG`, whose is 4 (**29.97**): its 75 frames last 2.5 s, as its audio does. FFmpeg's `ea` demuxer reports 25 for all of them. The game's codec takes the rate from the sequence extension (`mpeg2_sequence_extension`, `0x3B1600`): its table at `0x44BF88` (floats; 29.97003 for code 4) × ((n + 1) / (d + 1)), n and d 0 in every movie.

**The picture on the screen** (read 2026-10-11): the player stretches the frame over the whole screen (`movie_player_begin`, `0x253090`: the screen's width and height, the graphics object's `+0x54` and `+0x5C`, over the frame's, as the video texture's scale at (0, 0); its draw, `0x2543A8`, sets the orthographic view over the screen's size, then draws the texture's 16-pixel-wide strips with colour 0x80), and nothing there reads the screen mode. So a movie fills the frame the console sends: 4:3 on the display mode 0 is for, across the 16:9 display in the widescreen modes (anamorphic stretched; mode 1's band zoomed, if the movie is squeezed into the band, which isn't read). The Big Challenges' movies come in two cuts for that ([loading.md](../code/loading.md), *Movies*).

**The colour** (read 2026-10-11): the decoder (`rcmp_mpeg_open`, `0x3B07A8`) runs Sony's MPEG library (`0x4022F8` its init, `0x4023A8` the decoder made in a work area of w × h × 9/2 + 0x176C bytes, `0x4027F8` a callback) and asks it for each picture as **RGB32** (`rcmp_get_picture`, `0x3B0B08` → `mpeg_get_picture_rgb32`, `0x402600`: the mode word `+0xB0` 1; its RAW8 twin `0x402648`, mode 0, is never called), so the IPU's colour space conversion turns the YCbCr into RGB: BT.601 from limited range, as the port's (`na_mpeg2_decoder::frame_to_rgba_bt601_limited`). The library itself (`0x402000`–`0x410000`, the IPU's registers and DMA) isn't read line by line.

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

The intros' six channels by their loudness over the film: 0 and 2 a loud pair, 3 and 4 a quieter pair, 1 the DJ's voice in `INTRO_DJ` (otherwise alike), 5 apart. `INTRO` and `INTRO_DJ` are the same size and differ in their audio.

**How the game plays it** (read 2026-10-11; [sound.md](../code/sound.md), *Movie streams*): the AV stream's audio (`av_audio_create`, `0x3AE890`) is a stream voice of the sound library at the library's default play options (volume 127, `0x3B9B70`). Its header is `GSTR`, so `snd_gstr_header_parse` (`0x3BB8F0`) gives channel i of n the azimuth the library's start set for n channels; with the game's two speakers, `snd_voice_channel_gains` (`0x3C3430`) adds a trim to each (`0x44DDC8`) and scales it by the trim's level. Six channels land so: 0 at 0xC000 (left), 1 at 0 (ahead: 181/255 on each side), 2 at 0x4000 (right), 3 left, 4 right, 5 at level 0 (silent); two channels left and right. Every gain × the voice's factor, the driver's master / 127 (115/127 from the sound object's set-up). Ported in `ssx3-game`'s `ui/movie.rs` (`stream_gains`).

## Who plays them

The boot's `eabig`, `thx`, `intro`/`intro_dj`, the title's attract loop (`intro`), the gallery videos (`intro`, `mtnalive`, from `RWRDPS2.DAT`'s type 6), the bonus material's three trailers (`nfsxsell`, `nflxsell`, `st3xsell`); `ABC1`, `DBC2`, `EBC3` the NIS situations 0x1D–0x1F, played as World Circuit first enters the back country's events 14, 15 and 16 (`ABC1.mpc` in the anamorphic mode, the `…ws.mpc` cut otherwise; [loading.md](../code/loading.md), *Movies*).
