# To do and ideas

Work agreed in principle but not started, and loose ends. Each item says what's decided and what's still open. When one is started, move its details into the doc it belongs to (`install-plan.md`, `online.md`, `mods.md`, …) and strike it here.

## Releases of the game (PS2 only for now)

- **Decided:** PS2 releases only; GameCube, Xbox and GBA out of scope for now. Other PS2 releases than these three skipped.
- **Done (2026-10-18):** PAL 1.00, PAL 2.00 and NTSC-U are read ([releases.md](releases.md)): told apart by the executable's CRC, the executables matched function by function (`ssx3-extract release-map`), an address map for each checked into `ssx3_formats::release`, the first-run check takes all three, the changed code handled by release where the port has it (NTSC-U's 60 Hz passes, 448-line frame, mph default, options screen, screen position range; PAL 2.00's bragging rights id and peak jam text). The simulation's code is identical in all three.
- **Left:** NTSC-U's display set-up (`gfx_frame_swap`'s NTSC branch: the screen position's shift), its progressive-scan prompt, the fog's one-pass copy, PAL 2.00's rebuilt options screens' constructors: read them, then the PCSX2 items ([pcsx2-checklist.md](pcsx2-checklist.md) §5), ideally a trace of each release. The code map and `code-*` tools are PAL 1.00's (map an address with `Release::at`).

## Automatic updates and the release pipeline

- **Decided direction:** orchestrated in GitHub Actions. A version tag (or "Run workflow") builds Windows, Linux and macOS (`.github/workflows/build.yml`, prepared, never run), signs, and publishes a GitHub Release with the zips and a signed `latest.json`.
- **The update key:** a minisign/Ed25519 key the user generates; the private key as a GitHub secret in an *environment* that needs the user's approval per release, tags protected. The public key is built into the game.
- **In the game:** asks once whether to check for updates (it contacts the internet), checks `latest.json` at start-up, verifies the signature, downloads, swaps its own executable; re-extracts or asks for the image again if an update changes the installed data's layout.
- **Can be built and tested locally** against a fake release server before anything is published.

## Code signing

- **Recommended:** ship prebuilt zips; `INSTALL.md` explains SmartScreen's "More info → Run anyway"; apply to **SignPath Foundation** (free signing for open-source projects) for Windows. macOS needs the Apple Developer Program ($99/yr) for signing and notarization; Linux needs nothing (optional minisign signatures on downloads).
- **Considered and not recommended as the default:** building on the player's machine (avoids SmartScreen but needs the MSVC Build Tools, the Rust toolchain, 15–30 minutes and 8–16 GB of RAM). Could be documented as an option for enthusiasts.
- **Open:** whether to apply to SignPath, and whether macOS signing is wanted.

## A mod repository

- **Recommended design:**
  - A mod format with a Thunderstore-style `manifest.json`: name, author, version, the port version needed, dependencies, kind (gameplay or presentation, so online play compares gameplay mods as now), file hashes.
  - Layer 1, **data mods:** replacement or new game files layered over the data layer (`ssx3_formats::data`) in a load order; the texture overrides already work this way.
  - Layer 2, **code mods:** sandboxed WebAssembly scripts using the same named seams the built-in mods use. No native plugins (a downloaded DLL could do anything).
  - Layer 3, **the repository:** a CKAN-style Git index the user owns (manifests submitted by pull request, files hosted by the authors, hashes in the manifest), read by an in-game mod manager that installs, updates and switches mods; the built-in mods listed there too.
  - Also list the port on GameBanana for discoverability; mod.io later if hosted moderation and ratings are wanted.
  - **Policy:** new or modified content only, never copies of the original game files.
- **Open:** go-ahead, and who reviews submissions.

## Loose ends

- **Licence:** MIT, added 2026-10-18; the copyright line reads "Mrvandalid and the SSX 3 port contributors": the user may want their real name.
- **Install** (`install-plan.md`): *Choose another image* applies at the next start; the pad, mouse and real file dialog not tried by hand; the file dialog runs off the main thread (untested on macOS).
- **Audio:** 3 stereo MicroTalk bank sounds, where vgmstream doubles the left channel and the port decodes both: which the game plays is unchecked.
- **Online** (`online.md`): a punch's knockdown message checked only by a unit test; the two riders overlap at the shared finish spot; a server dying while confirming a rider's handover can reach some players and not others; the online map may only be offered in the Select layer's strip when in a room (unconfirmed).
- **The upper sky:** the port matches the game's code there; a PCSX2 screenshot from the same spot would confirm the look.
- **Carve mod:** whether it should apply to the player only (it currently affects the AI too).
- **Pending PCSX2 sessions** (`pcsx2-checklist.md`): a fresh boot into a race, two players, and later recordings (a lost board's spin, rivalry or revenge).
