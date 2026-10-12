# The settings file

The player's settings: the display settings and the mods to switch on. Display settings sit outside the port's rule ([AGENTS.md](../AGENTS.md), *Display settings*): they change how sharply and smoothly the game's state is shown, never the state. Mods are the rule's one exception ([mods.md](mods.md)). With no file (and no `--mod`), the run is the game with the port's display defaults.

Code: `crates/ssx3-game/src/settings.rs` (the file), `display.rs` (the display settings and applying them).

## Where it is

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\ssx3-port\settings.toml` |
| Linux and others | `$XDG_CONFIG_HOME/ssx3-port/settings.toml`, else `~/.config/ssx3-port/settings.toml` |
| macOS | `~/Library/Application Support/ssx3-port/settings.toml` |

`--settings <file>` reads (and saves to) another file; `--no-settings` ignores the file (the defaults, and nothing is saved). A missing file is the defaults; it is written only when something saves it (the settings overlay, to come).

## The faithful checks never read it

`ride-sim`, `ride-trace` and every test outside `ssx3-game` don't link it (it lives in `ssx3-game`). In `ssx3-game`, a `--trace`, `--screenshot` or `--frames` run (what agents run and compare) ignores the file unless `--settings` names one, so those renders don't change with whoever's machine they run on. Don't pass `--settings` to a check.

## Format

TOML. Every key is optional; a missing one is its default.

```toml
# Mods and packs to switch on (docs/mods.md; `ssx3-game --mod list`).
mods = ["qol"]

[display]
window = "windowed"      # windowed, borderless or fullscreen
width = 1600             # the window's size in windowed mode
height = 900
vsync = true
fps_cap = 0              # pictures a second at most; 0 = no cap
render_scale = 1.0       # 1.0 = the window's resolution, or "authentic"
authentic_rate = false   # one picture per 50 Hz frame, as the game draws
```

| Key | Values | Default | Flag | Takes effect |
|---|---|---|---|---|
| `mods` | a list of mod and pack names (or one comma-separated string) | none | `--mod` (joins the file's) | at start-up |
| `display.window` | `windowed`, `borderless` (the monitor's size, no border), `fullscreen` (exclusive, the monitor's current mode) | `windowed` | `--window` | live |
| `display.width`, `display.height` | 320–16384 | 1600 × 900 | `--window-size WxH` | live (windowed) |
| `display.vsync` | `true`, `false` | `true` (Bevy's `Fifo`, as before) | `--vsync on\|off` | live |
| `display.fps_cap` | 0 (none) or 10–1000 (also `"none"`) | 0 | `--fps-cap N\|none` | live |
| `display.render_scale` | 0.25–4.0, `"native"` (1.0) or `"authentic"` | 1.0 | `--render-scale` | restart; **not drawn yet** (below) |
| `display.authentic_rate` | `true`, `false` | `false` | `--authentic-rate on\|off` | live |

- **Bad entries:** an unknown key, a value of the wrong type or out of range, or an unknown mod name is warned about on stderr (`warning: settings <path>: …`) and left at its default; a file that isn't TOML is warned about and read as the defaults. Nothing in the file stops the game from starting.
- **Flags over the file:** a display flag replaces the file's value for that run only; a save writes the file's values (and the overlay's changes), never the flags'.
- **Mods:** the file's mods join `--mod`'s. A modded run is labelled as any (the title, the top right, the log, the ride log). A gameplay mod from the file is refused with `--trace` as `--mod`'s are (which only happens when `--settings` names the file, since a `--trace` run otherwise ignores it).
- **Cap and logic:** the logic ticks in `FixedUpdate` at the game's 60 Hz whatever the cap; the cap only waits out the rest of a frame before the next picture. `authentic_rate` is a 50 fps cap over `fps_cap`.
- **Saving:** `Settings::save` writes `settings.toml.tmp` beside the file and renames it over the file, creating the folder if needed; the file is rewritten whole, with comments of its own (comments added by hand are lost).

## For the settings overlay

The overlay edits the `Settings` resource's `display` and `mods`, clears the override of a value it sets (`overrides`), calls `save()`, then `display::apply(&settings.effective(), &mut window, &mut cap)` (or `apply_primary` with a `Query<&mut Window, With<PrimaryWindow>>` and `ResMut<FrameCap>`). Window mode, size, vsync, the cap and the authentic rate change at once. Mods are read from `Args` as the run starts (the race's constants, the seams), so a change to `mods` takes effect at the next start; so does `render_scale`.

## Not done yet

- **Render scale.** Only 1.0 is drawn. Another scale needs the 3D cameras to draw into an image of that size, upscaled onto the window; `authentic` the game's 512 × 512 frame, HUD included, upscaled with nearest filtering. The value is kept and saved, and a run warns that it isn't drawn (`display.rs`, `RenderScale`).
