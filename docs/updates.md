# Updates and the release pipeline

The port updates itself from GitHub Releases. Like the display settings this is the port's own feature, a launcher's, not the game's: it never touches the simulation, and the faithful checks (`ride-sim`, `ride-trace`, the traces, the literals, `--screenshot`/`--frames`/`--trace` renders) never run it.

## What a release is

A GitHub Release of the repository, tagged `v<version>`, holding:

- the players' zip from `python tools/package.py` (`ssx3-port-<version>-windows-x64.zip`: the exe, `README-player.txt`, the notices; never game data) and its `.sha256`;
- `latest.json`, the feed:

  ```json
  {
    "version": "0.2.0",
    "url": "https://github.com/Mrvandalid/SSX3-Bevy/releases/download/v0.2.0/ssx3-port-0.2.0-windows-x64.zip",
    "sha256": "…64 hex digits…",
    "size": 81234567,
    "notes": "Faster loads.",
    "minimum_version": "0.1.0",
    "exe": "ssx3-game.exe"
  }
  ```

  (`minimum_version` optional: an older game is told to download the release by hand, for a change the swap can't make, such as a new layout of the installed data; `exe` defaults to `ssx3-game.exe`, found in any folder of the zip);
- `latest.json.minisig`: its minisign signature (Ed25519, prehashed) by the update key.

The game reads `https://github.com/Mrvandalid/SSX3-Bevy/releases/latest/download/latest.json` (`ssx3_update::DEFAULT_FEED`; GitHub serves the newest non-pre-release's file there), or the settings' `[updates] url`, or `--update-url`'s. The repository (or a separate public releases repository, named by `url` in a later build) must be **public**: a private repository's release files need a login.

## The key

`tools/update/ssx3-update.pub` (key id 7C2972EC9B504161) is built into the game (`ssx3_update::PUBLIC_KEY`, `include_str!`). Its secret half stays with the maintainer (made with rsign2, password-protected) and, for the release job, in the GitHub environment `release` as the secrets `UPDATE_SIGNING_KEY` (the key file's text) and `UPDATE_SIGNING_PASSWORD`. Nothing in the repository reads it; tests make throwaway pairs (`ssx3-release keygen`).

A feed the key didn't sign, or one changed after signing (another version, another zip's hash), is refused; the zip must then be the signed size and SHA-256 to the byte. So the zip itself needs no signature, and its host (GitHub's redirect to its storage) needn't be trusted.

## In the game

`crates/ssx3-game/src/update.rs` over `crates/ssx3-update` (the feed, the check, the download, the swap):

1. **When:** a run with a settings file (`Args::updates`), not a `--screenshot`/`--frames`/`--trace` run, not `--no-settings`, not `--background`/`SSX3_BACKGROUND=1` unless `--update-url` is given (a rehearsal). Otherwise nothing of it runs and nothing is contacted.
2. **The question:** with `[updates] check` not in the settings file, a notice asks whether it may look for updates (it contacts github.com); Enter / Space / Y / Cross yes, Esc / Backspace / N / Circle no; the answer is written to the file. While a notice is up the game below sees no input (the overlay's gate, `ui/overlay/gate.rs`).
3. **The check:** if allowed, at start-up on a thread of its own: the feed and its signature fetched (10 s at most; any failure only logged), verified against the key, the version compared with `ssx3-game`'s crate version (`CARGO_PKG_VERSION`, semver). Never a frame waits for it.
4. **The offer:** "Version 0.2.0 is available. Update now?" with the size and the notes: yes or later (asked again at the next start).
5. **The update:** the zip downloaded (redirects followed; the progress shown), its size and SHA-256 checked against the signed feed, the exe taken out of it, written beside the running one as `ssx3-game.exe.new`, the running one renamed to `ssx3-game.exe.old` (Windows allows renaming a running exe, not removing it), the new one renamed into place; then started with the same arguments, and this run ends. Any failure says why ("The update failed: … The game is as it was.") and leaves the old exe in place. The next start removes `.old` (and a stray `.new`).
6. **A developer's build:** an exe in a Cargo target folder (a `CACHEDIR.TAG` above it) asks nothing and checks nothing at start ("update: skipped, a development build…" in the log); *Check now* still looks, installing is refused. `SSX3_UPDATE_DEV=1` lifts that.

The settings overlay's Game tab has *Check for updates at start* (the setting) and *Check for updates now* (its value says what was found: up to date, a version available, the error). The log's lines all start `update:`.

The swap is our own small rename (`ssx3_update::swap`), not the `self-replace` crate's: that one only replaces the running exe (so its swap can't be tested on a copy) and on Windows removes the old one through a helper process, where the rename and a removal at the next start are plainer.

**Online:** a hello carries the game's version (`Hello::game`, protocol 17) at a fixed place from now on, so a player on another version, on this protocol or a later one, is refused with "Bob has 0.2.0, you have 0.1.0: update to play together" ([online.md](online.md)).

**Rehearsal switches:** `--update-url <url>` (the feed), `SSX3_UPDATE_KEY=<public key file>` (checked with a throwaway key instead of the port's; logged as a warning), `SSX3_UPDATE_ACCEPT=1` (every question answered yes), `SSX3_UPDATE_DEV=1`.

## Making a release

`ssx3-release` (`crates/ssx3-update/src/bin/ssx3-release.rs`):

```text
cargo run --release -p ssx3-update --bin ssx3-release -- make-feed --zip <zip> --version 0.2.0 --url <zip's release url> --notes "…" [--minimum 0.1.0] --out latest.json
cargo run --release -p ssx3-update --bin ssx3-release -- sign latest.json [--key <secret key file>]   # else UPDATE_SIGNING_KEY; password UPDATE_SIGNING_PASSWORD
cargo run --release -p ssx3-update --bin ssx3-release -- verify latest.json [--key <public key>]      # else the built-in key
cargo run --release -p ssx3-update --bin ssx3-release -- keygen <dir>                                 # a throwaway pair, tests only
```

`make-feed` checks the zip holds the exe; `sign` never prompts.

**The release job** (`.github/workflows/build.yml`, prepared, never run): on a `v*` tag the packages are built (`tools/package.py` per platform), then the `release` job, in the environment `release` (which waits for the maintainer's approval), checks the tag is `ssx3-game`'s version, makes `latest.json` for the Windows zip (its notes the tag's message), signs it, verifies it with the built-in key, and creates the GitHub Release with the zips, their `.sha256`, `latest.json` and `latest.json.minisig` (`gh release create`). The tag's version is checked first, in its own job, before any building. Master builds too (on a change to `Cargo.lock` or the workflow, and weekly) so the dependency cache lives where tags can read it.

**The maintainer, once:** make the repository (or a releases repository) public; create the environment `release` (Settings → Environments) with yourself as required reviewer and the two secrets; protect `v*` tags (Settings → Rules). **Each release:** raise `version` in `crates/ssx3-game/Cargo.toml`, commit, `git tag -a v0.2.0 -m "What's new, one line"`, push the tag, approve the job.

## Tests

`cargo test --release -p ssx3-update`: the feed's parsing, the version compare, the built-in key, the swap and the clean-up, a dev build's detection; `tests/release.rs` signs with throwaway keys through `ssx3-release` (from the variables, an encrypted key with its password) and refuses another key, a changed version and a changed hash, then runs a release end to end against a small HTTP server on 127.0.0.1 (the feed, the signature, a redirect to the zip): the check, the download, the swap on a dummy exe in a temporary folder, and a corrupt, short or oversize download refused with the exe untouched.

Rehearsed by hand 2026-12-12 with a release build copied out of the target folder, a 0.2.0 build served from 127.0.0.1 and signed with a throwaway key (`--update-url`, `SSX3_UPDATE_KEY`, `SSX3_UPDATE_ACCEPT=1`, a scratch `--settings`, `--no-save`, `--background`): it downloaded, swapped itself, restarted as 0.2.0, which found itself up to date and removed the `.old`.
