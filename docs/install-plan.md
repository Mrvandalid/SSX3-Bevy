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

Order: 1 and 2 in parallel (separate crates), then 3 and 4 (they use 1 and 2), then 5 and 6.

## Rules kept

- No game data in the repository or the package; the port reads the player's own image.
- The faithful checks keep working from `extracted/` (the dev path) and, once step 1 lands, from the ISO too.
- Nothing contacts the internet; no installer that needs admin rights (a portable zip).
