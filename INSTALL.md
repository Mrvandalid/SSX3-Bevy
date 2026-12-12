# Playing the SSX 3 port

An unofficial PC port of SSX 3 (2003). It plays the game from **your own PS2 disc image**: the download holds no game data, and the port can't run without your image. It isn't affiliated with or endorsed by Electronic Arts.

## What you need

- Your own **SSX 3 PS2 disc** as an `.iso` image: the PAL release (SLES-51697, version 1.00 or 2.00) or the North American one (SLUS-20772). Make it from a disc you own with a PS2 disc-dumping guide for your computer; downloading someone else's image isn't legal where most players live. The Japanese and Korean releases aren't read. The North American disc plays as it does on an NTSC console (English only, miles an hour, 60 Hz).
- A 64-bit PC: Windows 10 or 11 (Linux and macOS builds may follow), a graphics card with Vulkan, DirectX 12 or Metal, and 3.6 GB free for the install (or none, playing from the image).
- A gamepad is best (Xbox, PlayStation and Switch Pro controllers work); the keyboard works too.

## Install and play

1. Download `ssx3-port-<version>-windows-x64.zip` and unzip it anywhere (your Documents, a games folder; no admin rights needed).
2. Run `ssx3-game.exe`. Windows may warn that the app is unrecognised (it isn't signed): *More info*, then *Run anyway*.
3. The first screen asks for your disc image: drop the `.iso` on the window, or click *Browse*.
4. The port checks the image, then offers:
   - **Install** (the default): copies the game's files out of the image once (3.5 GB, under a minute on an SSD), then checks them. Afterwards you can delete or move the image. An interrupted install picks up where it stopped. *Change the install folder* puts it elsewhere.
   - **Play from the image**: nothing copied, but the image must stay where it is (if it moves, the first screen comes back).
5. The game starts with its boot movies and the front end. Next time it starts straight there.

**Updates:** at the first start the port asks whether it may look for a newer version at each start (it contacts github.com). If you say yes and one is out, it offers it; *update now* downloads it, checks it was signed by the port's key, replaces `ssx3-game.exe` and starts again. Keep the unzipped folder somewhere you can write to (not `Program Files`). F1 → Game switches the check on or off, or looks now.

Settings: press **F1** (on a pad hold L3 and press Select; a Switch Pro controller: L3 and Minus) for the port's settings: display (resolution, frame-rate cap, window mode, widescreen), controls, mods, online play, and the Game tab (*Verify the install*, *Choose another disc image*).

Keyboard, while riding: A and D steer, W tucks, S brakes, Space jumps, Shift boosts, Q, E, 1 and 3 are the grab buttons (L1, R1, L2, R2), the arrows the D-pad.

## Where things are kept

| | Windows | Linux | macOS |
|---|---|---|---|
| Settings | `%APPDATA%\ssx3-port\settings.toml` | `~/.config/ssx3-port/settings.toml` | `~/Library/Application Support/ssx3-port/settings.toml` |
| Your saves (the memory card) | `%APPDATA%\ssx3-port\memcard.ssx3card` | `~/.config/ssx3-port/memcard.ssx3card` | `~/Library/Application Support/ssx3-port/memcard.ssx3card` |
| The install (the game's files) | `%LOCALAPPDATA%\ssx3-port\data` (or the folder you chose) | `~/.local/share/ssx3-port/data` | `~/Library/Application Support/ssx3-port/data` |

On Linux `$XDG_CONFIG_HOME` and `$XDG_DATA_HOME` move these if set.

**Saves:** the port has a memory card that is always inserted: the file `memcard.ssx3card` above (F1 → Game → *Memory card* shows where, and opens the folder). Save as the game does, from its save and load menu (Save Game), when World Circuit asks before you quit, or turn on the `autosave` mod; at the next start the game loads your newest profile, as it does from a PS2 card. Each save keeps the one before beside it as `memcard.ssx3card.bak`.

- **Back up** your saves by copying `memcard.ssx3card` somewhere safe (with the game closed). To go back to the previous save, close the game and rename `memcard.ssx3card.bak` to `memcard.ssx3card`.
- **Move** them to another PC by copying the file into the same folder there (with the game closed).
- **Another card**: start the game with `--save <file>` (a shortcut to `ssx3-game.exe --save "D:\saves\other.ssx3card"`, say) to use that file instead; `--no-save` plays without a card (nothing is saved).

## Uninstalling

Delete the unzipped folder, then the two `ssx3-port` folders above (the settings one holds your saves: copy `memcard.ssx3card` out first to keep them; and any `--save` file you made). Nothing else is written: no registry entries, no installer.

## Troubleshooting

- **"That is SSX 3, another release…"** or **"…a version of its executable the port doesn't know (CRC …)"**: the port reads the PAL discs (SLES-51697, 1.00 and 2.00) and the North American one (SLUS-20772); a modified or other release's image is refused.
- **"That isn't a disc image"**, **"…not SSX 3"**, **"That is a GameCube/Xbox image"**: pick the PS2 disc's `.iso` (not a `.bin`/`.cue` pair, a compressed `.chd` or `.cso`, or a zip: convert or unpack it to `.iso` first).
- **A damaged image or install**: the install checks every file it writes; if it reports damage, dump the disc again. To check an existing install, open F1 → Game → *Verify the install*. *Choose another disc image* there starts over at the first screen.
- **Not enough space**: the screen says how much is needed and free. Free some space, choose another folder (*Change the install folder*), or *Play from the image*.
- **No sound**: the port plays on the system's default output device as it was when the game started. Plug in or pick the headphones or speakers first, then restart the game.
- **The controller does nothing**: connect it before starting the game. A Switch Pro controller works over USB (Bluetooth may not). The game reads the keyboard and pads only while its window has focus. To change the buttons, F1 → Mods → `input-remap`.
- **The window is too small, or too slow**: F1 → Display (resolution, window mode, frame-rate cap, vsync).

## Online play

Ride the mountain with friends: F1 → **Online** → *Host a game*, and your friends *Join a game* with the code you give them. The walkthrough is in [docs/online.md](docs/online.md#new-player-walkthrough) (in the source repository).

## Mods

Optional changes to the game (no HUD, an HD texture pack, autosave, a photo mode…) are off unless you switch them on, in F1 → Mods. The list is in [docs/mods.md](docs/mods.md).
