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
3. The port checks the image (the executable's CRC: PAL 1.00 or 2.00 `SLES_516.97`, NTSC-U `SLUS_207.72`, [releases.md](releases.md); any other release is named and refused with a clear message until it's supported), shows the space needed, and **installs**: the game's files extracted once into the port's data folder, with a progress bar, then verified (decided 2026-10-18: extraction by default; the ISO can be deleted afterwards, loads are plain files, modding is easy). An interrupted install resumes. Nothing is converted: the audio is decoded as the game plays.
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
- Silent from the image until step 2 (done: below): what the dump's audio conversion made (the `.wav`s, `x.mus.bnk`, `x.ssb.l<loc>r<rid>.bnk`): music, speech, sounds, the movies' audio, the world's sounds. Their readers already go through `data` (the `.bnk`/`.hdr`/`.evt` headers and `WATRIG.ADL` load from the image), so native decoders only need to read the disc's files by their data paths (`data::read`/`data::open`).
- Left: ~~the `[game] iso`/`[game] data` settings keys and `--data`~~ (step 3, done); the tests that read `extracted/` directly still do.

### Step 2: done (2026-10-18)

`ssx3_formats::ea_codec`: the disc's codecs in Rust (survey and layouts in `docs/formats/ea-audio.md`, *Codecs*): EA-XA v1 (speech, music, most banks), EA-XA v2 (the movies' `GSTR` streams), EA MicroTalk revision 3 (817 bank sounds, one song's parts), PS-ADPCM and signed PCM8 (banks). No vgmstream, no ffmpeg, no WAVs: the game decodes from the containers through `data` (so from the image too).

- Sample-exact against vgmstream's WAVs (`crates/ssx3-formats/tests/ea_codec.rs`, `SSX3_EXTRACTED`): all 13,024 speech lines, 11,849 music parts, 8 movie tracks, 2,637 of 2,647 bank sounds and regions; the other 10 are known (vgmstream gives a stereo MicroTalk sound's left channel twice, we decode both; seven loops starting in their first frame differ in the ≤ 432 samples before the loop); 63 looped sounds differ only past their loop's end (never played). The MicroTalk decoder follows vgmstream's float arithmetic op for op (read off its executable) where the game's reads differ in grouping.
- The game: bank slots decoded when a bank loads (`Sounds::load_bank_data`; a bank's file or a world's kind-20 block, read from the `.ssb`: no `x.ssb.l…r….bnk`); music parts read block by block from the `.mus` (`ea_audio::read_stream` on `data::open`, only the part's bytes) and decoded when the deck queues them, the loop banks decoded from the `.mus` banks themselves (no `x.mus.bnk`); speech lines decoded from their `.dat` when played; a movie's audio from its `SC*` chunks. No WAV fallback is left (the decoders cover every file); `Pcm::from_wav` stays for the tests.
- Cost: 4,655 s of bank audio decodes in 0.86 s, 24,173 s of music in 3.4 s, 58,743 s of speech in 4.3 s (release; 5,000–14,000× real time): a 1.9 s music part is ~0.3 ms, a speech line ~0.3 ms. Memory as before (the same samples held, as floats; the music's parts cached per song as they play, as the WAVs were). A world's location banks: its `.ssb` read and its groups unpacked once, 0.29 s for BAM from the image.
- Checked: the crowd sequences and a music excerpt rendered offline (`SSX3_RENDER`) byte-identical before and after; `--iso` runs (`SSX3_SOUND_LOG`): a race with music, speech, the world's and the riders' sounds; the front end's boot movies with their audio.
- Left: `ssx3-extract audio` stays for tools and listening (the WAVs, the `.mpg`s); the step-1 note above about silence from the image no longer holds.

### Step 3: done (2026-10-18)

- **The choice at start-up** (`crates/ssx3-game/src/setup/mod.rs`, `choose`, tested): `--iso`, `--data <folder>`, `--world` in a dump; `SSX3_ISO` unless an `extracted/` is here; the settings file's `[game] data` (a verified install, or a dump) or `[game] iso` (if still there); an `extracted/` here; else the first-run screen. A player's source starts at the front end, a dev's at the viewer (`docs/settings.md`, *Where the game's data is*).
- **The check** (`ssx3_formats::installer::check_image`, tested on synthetic images and the retail one): an ISO 9660 whose `SYSTEM.CNF` boots `SLES_516.97` with PCSX2's CRC `CE942B2A` (the XOR of the executable's words, as the cheat file's name). Refused and named: another version of the PAL executable (its CRC), the NTSC-U release (`SLUS_207.72`), another SSX release (by the volume name), another PS2 game (its executable), a non-PS2 ISO, GameCube, Wii and Xbox images, and anything else ("isn't a disc image").
- **The screen** (`setup/screen.rs`, `AppState::Setup` before the boot's): `bevy_ui` with Bevy's font in the overlay's colours; drop the image on the window or Browse (`rfd` 0.17.2's dialog), the last error shown; then *Install (needs 3.53 GB; …)* [default], *Play from the image*, *Change the install folder…* (default `%LOCALAPPDATA%\ssx3-port\data`; `--data-dir`/`SSX3_DATA_DIR`), *Choose another image*. Mouse, keyboard, pads. Free space checked first (what an unfinished install there already wrote counted off). Done: `[game]` written, the data installed as the process's, the career's tables read again, `first_mode` run: the boot movies, in the same app.
- **The install** (`installer::install`, on a thread; tested: cancel, resume, a file cut short rewritten, damage found, repaired): `GameData::files` written with a 64-bit hash each, a line per finished file appended to `ssx3-port-install.txt` in the folder; a resumed run skips the files noted whose sizes match. Then verified: every size, and the hashes of the files of 1 MB or more and one small file in sixteen (reading back all 10120 took 45 s, nearly all opening small files a virus scanner had just seen; sampled, 4 s); only then `done`. A folder whose manifest lacks `done` is never played. Progress: files, GB, MB/s, time left; Cancel keeps what's done.
- **Numbers** (this PC, NVMe, image and install on different drives): 10120 files, 3.49 GB (`installer::PAL_BYTES`, checked by `tests/data_retail.rs`); the install ~9 s (about 1.8 GB/s) plus 4 s verifying; the resumed second half 6 s.
- **Game tab** in the overlay: the source, *Verify the install* (all files hashed), *Choose another disc image* (clears `[game]`; the screen at the next start).
- Evidence (scratch, the release exe copied alone into a folder): the screen, mid-install, verifying, then the front end in one run; an install cancelled at 40% and resumed; play from the image to the front end; restart straight to the front end; `--data` and `--iso` runs.

### Step 4: done (2026-10-18)

- Nothing the game reads at run time comes from the repo or the working directory: every WGSL shader was already an embedded asset (`embedded_asset!`), the overlay's and the screen's text use Bevy's built-in font, and the tables are the disc's. Only the HD texture pack (a mod, optional) is read from a folder of the player's. Checked: the exe alone in an empty folder plays from `--data <install>` and `--iso <image>` (`--ride 8 --auto`).
- `[profile.dist]` (LTO fat, one codegen unit, stripped, unwinding as `release`): `cargo build --profile dist -p ssx3-game`; `release` unchanged.

### Step 5: done (2026-10-18)

- **`tools/package.py`** (Python 3, no packages; Git Bash, PowerShell, Linux and macOS shells alike): `cargo build --profile dist -p ssx3-game --locked` (`--target` for another triple, `--skip-build` to package what's built), then a folder `ssx3-port-<version>-<git hash>/` with `ssx3-game[.exe]`, `README-player.txt` (`INSTALL.md` as text), the repository's `LICENSE*`/`COPYING*` (none yet: the script warns) and `THIRD-PARTY-NOTICES.txt`, zipped to `dist/ssx3-port-<version>-<os>-<arch>.zip` with a `.sha256` (`dist/` is ignored). The version is `ssx3-game`'s (0.1.0); a tree with uncommitted changes is refused unless `--allow-dirty` (then `-dirty` in the folder's name).
- **No game data:** every staged file and every entry of the finished zip is checked: only the package's own names; no disc-like name (`SLES_…`, `SYSTEM.CNF`) or extension (`.iso`, `.big`, `.ssb`, `.bnk`, `.mus`, `.dat`, `.wav`, `.mpg`, `.png`, …); no ISO 9660, ELF, BIG, RefPack, EA stream or texture, RIFF or MPEG magic; a text file over 4 MB or an exe over 400 MB refused. Any hit fails the run and deletes the zip.
- **Third-party notices:** `cargo-about` 0.9.2 (installed by the script into `<target dir>/tools` on first use; nothing system-wide), `tools/about/about.toml` (the accepted licences, the four platforms' targets, dev-dependencies left out, our unpublished crates left out; `webpki` 0.22.4's licence clarified: ISC and BSD-3-Clause) and `about.hbs` (a plain-text template): each licence, the crates under it, its text.
- **The exe's icon and version information** (Windows): `crates/ssx3-game/build.rs` with `winresource` =0.1.34 (needs the Windows SDK's `rc.exe`; without it the build warns and goes on without them): `icon/ssx3-port.ico`, our own drawing (a mountain and a board on a blue tile, no EA or SSX mark; `python -I tools/make_icon.py` draws it, `ssx3-port.svg` the same shapes), product name, description, the package's version. The window's own title-bar icon is still Bevy's default (not set at run time).
- **CI:** `.github/workflows/build.yml`, prepared and **never run**: on a `v*` tag or by hand, Windows x64, Linux x64 (Ubuntu 22.04 with ALSA, udev, X11, Wayland, xkbcommon), macOS x64 (`macos-13`) and arm64 (`macos-14`), Rust 1.96, `tools/package.py --target <triple>`, the zips kept as the run's artifacts. It publishes nothing.
- **Run here** (2026-10-18, Windows 11, the dist build from clean in 29 min with `-j 8`): `ssx3-port-0.1.0-windows-x64.zip` is **36.3 MB** (36,260,021 bytes): `ssx3-game.exe` 102.3 MB (36.2 MB packed), `THIRD-PARTY-NOTICES.txt` 877 KB (every crate's licence), `README-player.txt` 5 KB. Unzipped alone into an empty temp folder and run with a scratch settings file and install folder (`--settings`, `SSX3_DATA_DIR`, the setup hooks `SSX3_SETUP_PICK`/`_CHOOSE=install`/`_SHOTS`, `SSX3_SOUND_LOG`, no `SSX3_ISO`): the first-run screen, the image checked, installed (3.3 GB) and verified in about 12 s, `[game] data` written, then the boot movies with their audio (EA, THX, the intro), the front end's title and its music, in one run, no errors. The check refuses planted files (a `.ssb`, `SLES_516.97`, a BIG's magic, an ISO's first 40 KB renamed to a `.txt`).

### Step 6: done (2026-10-18)

[`INSTALL.md`](../INSTALL.md) for players (what you need, install and play, where things are kept per platform, uninstalling, troubleshooting, online play and mods pointers), shipped in the zip as `README-player.txt`; [`README.md`](../README.md) (new) starts with *Play it*, linking it, then the developers' pointers.

### Left

- **A licence for the port** (PLAN.md, *Licensing*): the repository has none, so the zip carries none; decide before publishing anything.
- ~~**Saves:**~~ done 2026-10-18: the memory card is always inserted, `memcard.ssx3card` beside `settings.toml` (`--save` names another, `--no-save` none; the reproducible runs have none unless `--save`), its previous version kept as `.bak` ([settings.md](settings.md#where-it-is)).
- Other regions and versions (NTSC-U `SLUS_207.72`, other PAL executables): the check names them; their offsets and tables differ.
- Signing (Windows Authenticode, macOS notarisation; unsigned downloads warn), a macOS `.app` bundle, Linux packaging beyond the zip (AppImage, Flatpak), the window's title-bar icon, auto-update (nothing contacts the internet today: an update check would need the player's consent), the CI workflow's first run.

Order: 1 and 2 in parallel (separate crates), then 3 and 4 (they use 1 and 2), then 5 and 6.

## Rules kept

- No game data in the repository or the package; the port reads the player's own image.
- The faithful checks keep working from `extracted/` (the dev path) and, once step 1 lands, from the ISO too.
- Nothing contacts the internet; no installer that needs admin rights (a portable zip).
