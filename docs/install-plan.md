# Installing the port: the plan

Goal (the user, 2026-10-18): a player needs nothing but their own PS2 image of SSX 3. No Rust toolchain, no extraction step, no vgmstream or ffmpeg, no command line.

## Today

- Build from source with Cargo.
- `ssx3-extract extract <iso> extracted`: a full dump, 13 GB with the converted audio.
- `ssx3-extract audio extracted`: every sound, stream and movie track converted to WAV by vgmstream, the movies to `.mpg` by ffmpeg (both external programs).
- The game reads everything under `extracted/` (paths derived from `--world`'s, `extracted/DATA/…`), settings and saves under `%APPDATA%\ssx3-port`.

## The player's experience (target)

1. Download the port (one archive per platform: the executable and its licence notes; no game data, ever).
2. Run it. With no game data installed, the first screen asks for the disc image: drop the ISO on the window, or Browse (a native file dialog).
3. The port checks the image (the PAL 1.0 executable's CRC, `SLES_516.97`; any other release is named and refused with a clear message until it's supported), shows the space needed, and **installs**: the game's files extracted once into the port's data folder, with a progress bar, then verified (decided 2026-10-18: extraction by default; the ISO can be deleted afterwards, loads are plain files, modding is easy). An interrupted install resumes. Nothing is converted: the audio is decoded as the game plays.
4. An option on that screen (and `--iso`) plays straight from the image instead, for players short on disk space; then the ISO must stay where it is (if it moves, the screen comes back). Settings and saves stay in the user's config folder.

## How

| Step | What | Why |
|---|---|---|
| 1. Game data from the image | A read-only virtual file system (`ssx3-formats` or a new `ssx3-data` crate): ISO 9660 and the game's `.BIG` archives read in place, files by the same paths as under `extracted/`, lazily, with a small cache; the dev path (`extracted/`) kept behind the same interface. Every reader of `extracted/…` goes through it. | No 13 GB dump, no first-run wait. |
| 2. Native audio | Decoders in Rust for the codecs the disc uses (EA-XA ADPCM in the streams, EA MicroTalk in the banks, PCM, whatever else the survey finds), checked sample for sample against vgmstream's WAVs; the game decodes at load/stream time from the image. The movies' audio the same way (the video is already decoded by the port). | No vgmstream, no ffmpeg, no conversion step. |
| 3. First-run screen and install | A small screen before the boot movies: "Choose your SSX 3 disc image" (drag and drop, Browse via a native dialog, the last error shown), the check, then the install: the game's files extracted in-process (the step-1 reader; the same layout as `extracted/` minus converted audio) into the port's data folder (`%LOCALAPPDATA%\ssx3-port\data` and the platforms' equivalents, or a folder the player picks), a progress bar, resumable, verified; the data folder saved in the settings file (`[game] data = …`), or the ISO's path (`[game] iso = …`) with "play from the image". `--iso`, `--data`, `SSX3_ISO` override; the dev `extracted/` still works. | The only thing asked of the player. |
| 4. Self-contained executable | Everything the game needs that isn't on the disc (shaders, the port's own fonts or images, the HRTF model…) embedded in the binary; a release profile (LTO, stripped); no files beside the exe needed. | Unzip and run. |
| 5. Packaging | A `tools/package` script producing `ssx3-port-<version>-windows-x64.zip` (the exe, README for players, licence notes, third-party notices); a CI workflow file for Windows, Linux and macOS builds, prepared but not run (publishing is the user's call). | One download. |
| 6. Player docs | `INSTALL.md` for players (three steps), troubleshooting (wrong region, a damaged image, where settings and saves are). | |

### Step 1: done (2026-10-18)

`ssx3_formats::data` (in `ssx3-formats`, not a new crate: its own loaders and every crate already depend on it, and it needs its ISO, BIG and RefPack readers). A `GameData` is an extracted folder or the image: ISO 9660 directories indexed at open (well under a millisecond), each `.BIG` (and the archives nested in them, compressed or not: the speech headers, the cinematics' `SCDAT.BIG/data/scripts/*.big`) indexed the first time a path goes into it, members read in place by positional reads (thread-safe, no shared cursor) and decompressed when read, a 384 MB LRU cache of decompressed files up to 64 MB. `install()` makes one the process's; the free functions (`read`, `read_to_string`, `exists`, `is_file`, `is_dir`, `read_dir`, `open` for ranged reads, `len`) replace `std::fs`'s for every reader of game data: a path under the source's root (the dump, or the virtual `<disc>`) comes from it, any other (settings, saves, traces) from the disk; with nothing installed they are `std::fs`'s. For the installer: `GameData::files()` lists every file of the disc's data in `extract`'s layout with its stored size, and `extract_to(dir, progress)` writes them.

- The game: `--iso <image>` (else `--world`'s dump, else `extracted/` when there, else `SSX3_ISO`); `--world` takes a data path (`DATA/WORLDS/…`) or a dump's. `ride-sim`/`ride-trace --iso`; `SSX3_TRACES_FROM_ISO=1` runs `tests/traces.rs` from the image (same score).
- Checked: `tests/data_retail.rs`: all 10120 files of the disc (3.49 GB) read byte-identical to `extracted/`, in both directions (every archive indexed in 1.4 s, all read in 4.7 s). Screenshots byte-identical from the image and the dump (`--motion tick`): `--ride 8 --auto --frames 14000`, `--frontend --frames 1500` and `6000` (the boot movies streamed from the image), `--circuit --event ABC1 --auto --frames 6000`.
- Load times: start-up to the front end 1.35 s both; BAM loaded in 2.0 s both (before listing stopped decompressing every nested archive, 2.3 s from the image).
- Silent from the image until step 2: what the dump's audio conversion made (the `.wav`s, `x.mus.bnk`, `x.ssb.l<loc>r<rid>.bnk`): music, speech, sounds, the movies' audio, the world's sounds. Their readers already go through `data` (the `.bnk`/`.hdr`/`.evt` headers and `WATRIG.ADL` load from the image), so native decoders only need to read the disc's files by their data paths (`data::read`/`data::open`).
- Left: the `[game] iso`/`[game] data` settings keys and `--data` (step 3); the tests that read `extracted/` directly still do.

Order: 1 and 2 in parallel (separate crates), then 3 and 4 (they use 1 and 2), then 5 and 6.

## Rules kept

- No game data in the repository or the package; the port reads the player's own image.
- The faithful checks keep working from `extracted/` (the dev path) and, once step 1 lands, from the ISO too.
- Nothing contacts the internet; no installer that needs admin rights (a portable zip).
