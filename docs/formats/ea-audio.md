# EA audio streams and music (`SCHl`, `BNKl`, `xDFP`)

We parse only the containers (`ssx3_formats::ea_audio` splits joined streams), and vgmstream decodes the samples. Checked on the retail disc by converting every file and opening every resulting WAV.

## Block streams (`SCHl`)

A stream is a run of blocks. Each block has a 4-byte tag and a u32 LE size that counts the 8-byte block header:

| Tag | Block |
|---|---|
| `SCHl` | header: `PT` patch tags (sample rate, channels, codec) |
| `SCCl` | count |
| `SCDl` | sample data, repeated |
| `SCEl` | end |

**Speech files join many streams.** Each `.dat` in `SPEECH.BIG` and the four language archives holds one stream per voice line, back to back, separated by zero padding. That's 410 files and 13,024 lines in all. vgmstream reads only the first stream of a file, and only with an EA extension, so `ssx3-extract extract` writes each stream as `x.dat.NNN.asf`. The 410 `.hdr` files next to them probably index the lines; not examined.

## Banks (`BNKl`)

Sound effect banks, with one subsong per sound (EA MicroTalk, 16–22 kHz mono). Found as `.bnk` in `AUDIO.BIG`, `SCRIPTS/SOUNDDBG.BIG` and `AUDIO/*.BNK`, and also under `.mus` names: the 38 music loop banks (`*loops0.mus`, `Peak*_Ovr0.mus`). vgmstream opens a bank only with a bank extension, so `ssx3-extract audio` hard-links those as `x.mus.bnk`.

## Interactive music (`xDFP` maps)

A song is a map (`.mpf`, starting `xDFP`) of segments, plus a data file (`.mus`) holding the segments as `SCHl` streams (EA-XA, 32 kHz). vgmstream opens the map and finds the data file by name. Most segments are stereo, and 210 have six channels (three stereo layers).

- **The pairing is in `CONFIG/MUSIC.INF`:** per song, `PATHDATA` (map), `MUSDATA` (data) and `LOOPDATA` (loop bank). Four maps use a differently named data file (`mxpx.mpf` → `mxpxsong.mus`, `PeakNAmb.mpf` → `PeakN_Strm.mus`). `ssx3-extract audio` writes these pairs to a `.txtm` file in the map's folder, which vgmstream reads.
- **`.mpf` is also the character model extension** (`CHAR/MDLPS2.BIG`). Tell them apart by the `xDFP` magic.

## Movies (`MPCh`)

`MOVIES/*.MPC` are EA chunk files wrapping MPEG-2 video, 512 × 448 at 25 fps, with no audio track. ffmpeg's `ea` demuxer reads them, and `ssx3-extract audio` copies the video stream unchanged into `x.MPC.mpg`.
