# The settings file

The player's settings: the display settings, the mods to switch on, and the port's debug drawings. Display settings sit outside the port's rule ([AGENTS.md](../AGENTS.md), *Display settings*): they change how sharply and smoothly the game's state is shown, never the state. Mods are the rule's one exception ([mods.md](mods.md)). With no file (and no `--mod`), the run is the game with the port's display defaults.

Code: `crates/ssx3-game/src/settings.rs` (the file), `display.rs` (the display settings and applying them), `render/present.rs` (the render scale), `ui/debug.rs` (the debug switches, the frame-time readout and graph).

## Where it is

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\ssx3-port\settings.toml` |
| Linux and others | `$XDG_CONFIG_HOME/ssx3-port/settings.toml`, else `~/.config/ssx3-port/settings.toml` |
| macOS | `~/Library/Application Support/ssx3-port/settings.toml` |

`--settings <file>` reads (and saves to) another file; `--no-settings` ignores the file (the defaults, and nothing is saved). A missing file is the defaults; it is written only when something saves it (the settings overlay, below).

**The memory card** sits beside it: `memcard.ssx3card` in the same folder (`%APPDATA%\ssx3-port\memcard.ssx3card`; `crates/ssx3-game/src/save.rs`, `default_card_path`). It is always inserted, as a PS2's card would be: the game's own card flows (the boot's card check, the memory card screens, World Circuit's save question, the `autosave` mod) read and write it. `--save <file>` uses another file instead; `--no-save` runs without a card (a game with no card: nothing is saved). Each write keeps the card it replaces as `memcard.ssx3card.bak` (one generation; both written through a `.tmp` file and renamed, so neither is ever half-written), and a card that can't be read is read from the backup. The overlay's Game tab shows the card's path.

## The faithful checks never read it

`ride-sim`, `ride-trace` and every test outside `ssx3-game` don't link it (it lives in `ssx3-game`). In `ssx3-game`, a `--trace`, `--screenshot` or `--frames` run (what agents run and compare) ignores the file unless `--settings` names one, and runs without a memory card unless `--save` names one (it never reads or writes the player's card), so those renders don't change with whoever's machine they run on; they draw with `motion = "tick"` unless `--motion` asks ([below](#motion-between-ticks)), so a picture doesn't change with the frame's timing either. Don't pass `--settings` to a check.

## Format

TOML. Every key is optional; a missing one is its default.

```toml
[mods]
# Mods and packs to switch on (docs/mods.md; `ssx3-game --mod list`).
on = ["qol", "visual"]

[mods.options.fine-terrain]   # a mod's options (docs/mods.md, Options); a mod off ignores its own
detail = 4
fade = 100

[mods.options.hd-textures]
pack = "ssx3-hd-textures"         # a text: the HD pack's folder
overrides = "textures-override"   # a text: your own textures' folder
ambiguous = true                  # a switch
snow = true
budget = 2048                     # MB

[mods.options.input-remap]        # the pads' buttons, by their place on a PlayStation pad
pad1_cross = "circle"             # gamepad 1: the game's Cross (jump, confirm) on the right face button
pad1_circle = "cross"
pad2_l1 = "none"                  # gamepad 2: L1 on no button
dead_zone = 10                    # % of the stick's travel (20: the port's)
curve = 1.5                       # 1 linear (the game's), up to 3

[display]
window = "windowed"      # windowed, borderless or fullscreen
width = 1600             # the window's size in windowed mode
height = 900
vsync = true
fps_cap = 0              # pictures a second at most; 0 = no cap
render_scale = 1.0       # 1.0 = the window's resolution, 0.25-4.0, or "authentic"
authentic_rate = false   # one picture per 50 Hz frame, as the game draws
motion = "smooth"        # "smooth": what moves drawn between ticks; "tick": each tick as it stands

[overlay]                # the settings overlay's own colour (HSL) and opacity
hue = 220
saturation = 45
lightness = 6
opacity = 85

[input]                  # the mods' Select layer (docs/mods.md, The Select layer)
select_layer = "both"    # "both": tap Select then the button, or hold Select with it; "latch" or "hold"
select_timeout = 2       # s a tap waits for its button, 0.5-10

[debug]                  # the port's own drawings and readouts: all off by default
race_line = false        # the race line, red
ai_lines = false         # the AI's lines, yellow
splines = false          # the world's splines (the scripts' and fireworks' paths)
bones = false            # the riders' skeletons (key B)
readouts = false         # the viewer's line at the top left, [autopilot] with it (key H)
fps = false              # frames a second, frame time, the last second's worst frame
frame_graph = false      # the last 240 frames' times
```

| Key | Values | Default | Flag | Takes effect |
|---|---|---|---|---|
| `mods.on` | a list of mod and pack names (or one comma-separated string); the older top-level `mods = [...]` is read the same | none | `--mod` (joins the file's) | at start-up; from the overlay, presentation mods at once and gameplay mods next race |
| `mods.options.<mod>.<key>` | a number the option takes, `true` or `false` for a switch, a quoted name for a named choice (`marked = "cleaned"`), a quoted text for a text ([mods.md](mods.md), *Options*) | the option's default | none | as the mod's kind: a presentation mod's at once, a gameplay mod's next race (`hd-textures`' folders: from the next load; the `online` mod's texts as the game starts; the overlay types a text, *Typing a text* below) |
| `display.window` | `windowed`, `borderless` (the monitor's size, no border), `fullscreen` (exclusive, the monitor's current mode; at start-up the primary monitor, later the one the window is on) | `windowed` | `--window` | live |
| `display.width`, `display.height` | 320–16384 | 1600 × 900 | `--window-size WxH` | live (windowed) |
| `display.vsync` | `true`, `false` | `true` (Bevy's `Fifo`, as before) | `--vsync on\|off` | live |
| `display.fps_cap` | 0 (none) or 10–1000 (also `"none"`) | 0 | `--fps-cap N\|none` | live |
| `display.render_scale` | 0.25–4.0, `"native"` (1.0) or `"authentic"` | 1.0 | `--render-scale` | live ([below](#the-render-scale)) |
| `display.authentic_rate` | `true`, `false` | `false` | `--authentic-rate on\|off` | live |
| `display.motion` | `"smooth"`, `"tick"` ([below](#motion-between-ticks)) | `"smooth"` (`"tick"` in a `--trace`, `--screenshot` or `--frames` run) | `--motion smooth\|tick` | live |
| `overlay.hue`, `.saturation`, `.lightness`, `.opacity` | 0–359°; 0–100%; 0–50%; 30–100% (the Overlay tab's rows step 10°, 5%, 1%, 5%) | 220, 45, 6, 85 (the panel's dark blue) | none | live: the panel is its own preview |
| `input.select_layer` | `"both"`, `"latch"` (a tap of Select, then the button), `"hold"` (Select held with the button) | `"both"` | none | live |
| `input.select_timeout` | 0.5–10 (s; the Display tab steps 1, 1.5, 2, 3, 5, 10) | 2 | none | live |
| `debug.*` | `true`, `false` | `false` (all) | `--debug race-line,splines,…\|all` (joins the file's; `--bones` is `bones`) | live |

- **Bad entries:** an unknown key, a value of the wrong type or out of range, or an unknown mod name is warned about on stderr (`warning: settings <path>: …`) and left at its default; a file that isn't TOML is warned about and read as the defaults. Nothing in the file stops the game from starting.
- **Flags over the file:** a display flag replaces the file's value for that run only; a save writes the file's values (and the overlay's changes), never the flags'.
- **Mods:** the file's mods join `--mod`'s. A modded run is labelled as any (the title, the top right, the log, the ride log). A gameplay mod from the file is refused with `--trace` as `--mod`'s are (which only happens when `--settings` names the file, since a `--trace` run otherwise ignores it).
- **Cap and logic:** the logic ticks in `FixedUpdate` at the game's 60 Hz whatever the cap; the cap only waits out the rest of a frame before the next picture. `authentic_rate` is a 50 fps cap over `fps_cap`.
- **Debug:** none of these is the game's; with no file a run draws none, so a `--screenshot` render is the game's picture (until 2026-10-13 the race line and the splines were drawn by default, and the `[autopilot]` mark with `--auto`: renders made before then show them). A tool run that wants one asks with `--debug` (`--trace`'s markers of the game's riders, `trace_view.rs`, are the trace view's and always drawn). B and H are the Bones and Ride readouts rows' keys: a press switches the row as the overlay would, and saves. The race line's old keys 1, 2 and 3 are gone: 1 and 3 are L2's and R2's grabs on the keyboard, so a grab switched the race line. T, the autopilot (a tool's), works only with `--auto` or one of these rows on (B and H included), never in a plain player's run.
- **The pads' remap** (`input-remap`, [mods.md](mods.md#input-remap)): `pad<n>_<action>` for gamepad 1 and 2 (any further pad takes pad 2's table) and each of the PS2 pad's sixteen buttons, `cross`, `circle`, `square`, `triangle`, `l1`, `l2`, `r1`, `r2`, `l3`, `r3`, `select`, `start`, `up`, `down`, `left`, `right`: the button (one of the same names, or `"none"`) that does that action. Names are places on a PlayStation pad, whatever the controller: `cross` is the bottom face button (Xbox A, Switch B), `circle` the right, `square` the left, `triangle` the top. A key left out is its own button; a file of defaults reads back as the defaults. `dead_zone` (0–60, %) and `curve` (1–3) shape both sticks. The keyboard isn't remapped (its keys are the port's, not the game's); the overlay's own keys are read before the mapping, so F1, L3 + Select and the overlay's moves stay where they are whatever the tables say. The overlay binds a button by a press too (below, *Binding a button*).
- **Saving:** `Settings::save` writes `settings.toml.tmp` beside the file and renames it over the file, creating the folder if needed; the file is rewritten whole, with comments of its own (comments added by hand are lost).

## Where the game's data is: `[game]`

```toml
[game]
data = "C:/Users/you/AppData/Local/ssx3-port/data"   # an install's folder
# iso = "D:/isos/SSX 3.iso"                          # or the PS2 disc image played from
```

Written by the first-run screen (`crates/ssx3-game/src/setup/`, [install-plan.md](install-plan.md) step 3) once an install is verified (`data`) or the player chose to play from the image (`iso`); cleared by the overlay's Game tab, *Choose another disc image*. At start-up the data is the first of: `--iso <image>`, `--data <folder>`, `--world` in a dump; `SSX3_ISO` unless an `extracted/` is in the working directory; `[game] data` (only an install whose manifest says it was verified, or a folder of the game's files without a manifest, a dev's dump; an unfinished install brings the screen back, offering to resume it) or `[game] iso` (if the file is still there; else the screen, saying so); an `extracted/` in the working directory; else the first-run screen. A player's data (the flags `--iso` and `--data`, the file's, the screen's) starts at the front end unless a flag asks for another start (`--ride`, `--follow`, `--anim`, `--world`…); a dev's (`extracted/`, `SSX3_ISO`) at the viewer, as before. A `--screenshot`/`--frames`/`--trace` run ignores the file, so it never picks the data for a check unless `--settings` names one.

The install folder offered is `%LOCALAPPDATA%\ssx3-port\data` (`~/Library/Application Support/ssx3-port/data`, `$XDG_DATA_HOME/ssx3-port/data`); `--data-dir <folder>` or `SSX3_DATA_DIR` names another (tests: never install into the real one).

## Updates: `[updates]`

```toml
[updates]
check = true                                          # look for a newer version at each start
# url = "https://github.com/Mrvandalid/SSX3-Bevy/releases/latest/download/latest.json"
```

`check` is asked once, at the first start of a player's run (a notice: Enter / Cross yes, Esc / Circle no), and kept here; left out, the next start asks again. `url` is the release feed, the one above unless given (`--update-url` overrides both for a run). Never read in a `--screenshot`/`--frames`/`--trace` run, a `--no-settings` one or a `--background` one (unless `--update-url` is given): [updates.md](updates.md).

## The settings overlay

The port's own menu for this file, over everything (the game's menus, HUD and movies too) and apart from the game's menus. Code: `crates/ssx3-game/src/ui/overlay/` (`mod.rs` the state and the camera, `gate.rs` the input, `model.rs` the rows and what a press does, tested; `ui.rs` the drawing, in [`bevy_immediate`](https://github.com/PPakalns/bevy_immediate) 0.8).

| | Keyboard | Pad | Pro Controller |
|---|---|---|---|
| Open, close | F1 | L3 + Select (hold L3, press Select) | L3 + Minus (hold the left stick in, press Minus) |
| Move | Up, Down | D-pad, left stick | D-pad, left stick |
| Change a value (Mods tab: also the next column, Right, or back, Left) | Left, Right | D-pad, left stick | D-pad, left stick |
| Switch, or the next value | Enter, Space | Cross | B (bottom) |
| Back (Mods tab: one column left; else close) | Backspace | Circle | A (right) |
| Close | Esc | Start | Plus |
| Type a text (a text row) | the keys; Enter keeps, Esc drops | the on-screen keys: D-pad moves, Cross types, Square deletes, Triangle shifts, Start keeps, Circle drops | the same by position (B types, Y deletes, X shifts, Plus keeps, A drops) |
| Tab | Tab, Shift+Tab, Page Up/Down | L1, R1 | L, R |
| Bind a pad's button (`input-remap`'s button rows) | Enter, then the button on the pad; Esc cancels | Cross, then the button; Start cancels | B, then the button; Plus cancels |

**Typing a text** (a text option: the `online` mod's room, signalling server, name, STUN and TURN servers, TURN user and password, this PC's server port, `hd-textures`' folders; on the Mods tab or the Online tab): Cross or Enter on its row (or a click on it) starts typing it: the row shows the text with a cursor and the footer says the keys. A secret (the TURN password, `ssx3_mods::is_secret`) shows as stars, on its row and while typed; the settings file keeps it as written, in plain text. A text kept empty is kept as empty; for the `online` mod's `stun`, empty (or the line left out) is the default STUN server and only `none` is none ([online.md](online.md), *Playing over the internet*). The PC keyboard's characters go to it as typed (`KeyboardInput`'s logical keys, so the layout and Shift are the system's; at most 120 characters, no control characters), Backspace deletes the last, Enter keeps it, trimmed, and saves the file at once, Esc (or F1 closing the overlay) drops it. While it types, nothing else of the overlay's moves. **On a pad, the on-screen keyboard** (`osk.rs`, drawn under the list in the overlay's look while a text is typed; the game's own keyboard, the front end's name entry, has no `.:/` and lives on its screen): the letters, the digits with `.:/`, then `-_@`, Shift, Space, Delete and Done; the D-pad or the left stick moves its cursor (wrapping; the arrows too), Cross types the key under it (Done keeps the text), Square deletes, Triangle switches Shift, Start keeps, Circle drops. A click on a key types it. `SSX3_OVERLAY_KEYS`' `type=<text>` types `<text>` (its case kept) while a text is being typed, `key` presses the on-screen key under the cursor (`up`, `down`, `left`, `right` move it); `confirm` keeps the text, `back` drops it (`model::text_row`, `gate.rs`; tested: `a_text_option_is_typed_not_stepped`, `the_online_name_is_reached_from_the_mods_tab`, `osk`'s tests). The `online` mod's texts apply at the next Host or Join (*applies at the next Host or Join*).

**Binding a button** ([mods.md](mods.md#input-remap), *Press to bind*): Cross or Enter on one of `input-remap`'s button rows waits up to 5 s for the next button pressed on that table's pads, the footer prompting and the row counting down, and binds it (an action already on it swaps onto the old button, or is cleared when there was none; the status says which). While it waits every pad button is the capture's (the overlay's own moves too); Esc or Start cancels, a click cancels, and F1 or L3 + Select still close the overlay (L3 or Select alone is bound when let go). Left and Right still step the row through the buttons.

The Pro Controller is a Bevy gamepad like the others (`procon.rs` reads it over HID and passes it on in the standard layout, by position: B is South/Cross, A East/Circle, Minus Select, Plus Start), so its column is the pad's.

The mouse works too: a click on a tab, a row (as Cross; on the Mods tab it picks the row and focuses its column, and the `[x]` box switches), its `<` or `>`, or Close; the wheel scrolls the list under the pointer (each of the Mods tab's columns its own; `ui::wheel`, as Bevy's UI keeps a scroll position but doesn't move it), and the lists stop following their picked rows until the next key or click. Held directions repeat. Shift+F1 is the viewer's list of drawing passes (`render/passes.rs`; F1 was, before the overlay). L3 + Select: the game reads Select's press (`ResetPath`, `UISelect`) but no use of L3 held with it; hold L3 first so Select's press goes to the overlay, not the game.

**While it's open** the keyboard, the mouse and the pads are its alone: the game sees nothing pressed (the keyboard's and the mouse's `ButtonInput`, every `Gamepad`'s buttons and sticks), and a key or button still held as it closes stays hidden until let go, so the press that closes it never reaches the game. A race underneath takes the game's own pause, as Start would (`ui/hud.rs`, `pause`: the pause menu opens and the sound pauses), wherever the game allows a pause; where it doesn't (the countdown, a cinematic that can't be paused, the results) and in the front end, the game runs on without input, and its pause comes as soon as it may. Closing the overlay ends the pause it took the way the player would, by the pause menu's Back (Triangle; `ui/hud.rs`, `pause`, presses it each tick until the menu, done with its transition in, takes it), so the menu, the game-state word and the sound end as the game's do; a pause the player took before opening the overlay stays. A `--trace` replay isn't paused (the replay is the trace's), only its keys held; nor is a race under `--overlay`'s overlay, open from the start for pictures of it over the game.

**Display tab:** window mode, window size (the common sizes and the present one), vsync, frame cap (Off, 30, 50, 60, 120, 144, 240, and a present value not among them), render scale (authentic, 0.5, 0.75, 1.0, 1.5, 2.0, and a present value not among them), the authentic 50 Hz rate, motion (Smooth, Each tick), and the mods' Select layer (`[input]`: *Mods' Select layer* Tap or hold, Tap, Hold; *Select tap waits*, the timeout; [mods.md](mods.md#the-select-layer)), which only matters with a mod that has pad actions on. All apply at once; the size is used when windowed. A value set clears its command-line flag for the run.

**The Overlay tab** (`[overlay]`, `settings::OverlayColour`): the panel's colour as hue, saturation and lightness, and its opacity (30–100%, 85 by default; the strip takes 10% more), applied each frame so the panel shows a change as it's made; below 100% the picture shows through, so there is no separate see-through look (and no dimming). Rows rather than bevy_immediate's colour picker (Bevy's feathers widgets: a colour plane and sliders), which is mouse-only and needs features the port doesn't build.

**Minimised** (`overlay::Shown`): F2, or R3 on a pad, switches between the panel and a strip at the bottom with the tab, the focused setting and its value, which the keys still move and change, so the picture behind can be watched while a setting changes. It lasts for the run; a script's key is `look` (`SSX3_OVERLAY_KEYS`).

**Mods tab:** three columns, as a file browser's (`model::columns`, `model::mods_press`; the panel takes 94% of the window's width and 92% of its height for them). **Left, the packs:** *Original game (all mods off)* at the top, then each pack no other pack holds, a pack it holds under it, indented (a row of its own, under each pack holding it, so it can be switched alone), and last *Other mods*, the mods in no pack. A pack's row shows `[x]` and "on" with all its mods on, `[ ]` and "off" with none, `[-]` and "partly on (n of m)" with some, and what it is for; its switch (Cross, Enter, a click on its box) turns all of them on, or with all on, off. **Middle, the picked pack's mods:** each with its box, its kind and when it applies. A pack held by another is flattened into it: the outer pack's column lists the inner one's mods too, once each, marked "through <pack>" (a fourth column for one level of nesting reads worse than the mark, and the inner pack has its own row on the left). *Original game*'s column is empty, and says so. **Right, the rest of the window: the picked mod's details and settings:** its box and name, on or off, its kind, when a change applies, its summary, the packs it is in ("through" the inner pack when it came that way), then its options ([mods.md](mods.md), *Options*): each a row with `<` value `>`, what it does and when it applies; shown whether the mod is on or off (the values are kept, and used while it's on), "This mod has no settings." when it has none. With no mod picked (*Original game*) it shows the pack's row. **Keys:** Up and Down move in the focused column (wrapping). Right moves the focus one column right (from a pack into its mods, from a mod into its settings, even when it has none: they say so); in the settings it steps the picked option on, and Left steps it back, at its first value too (a list wraps, a range holds at its end): Circle (Backspace) leaves the settings. Elsewhere Left, Circle and Backspace move the focus one column left; at the packs, Circle and Backspace close the overlay, as on the other tabs, and Left does nothing. Cross (Enter) switches the focused row: a pack (all its mods), a mod, or in the settings the next value. Cross stays the switch, as on the other tabs, rather than also moving into a pack: Right does that, so a pack is switched without leaving its column. The focused column has a lit edge and ground and its picked row is lit; a picked row in another column is shown fainter. Each column keeps its pick while the focus is elsewhere; picking another row starts the columns right of it at their tops. The picks last for the run (not kept in the file); a column scrolls to keep its picked row in view. The file keeps a pack held whole by its name (`model::canonical`). Presentation mods apply at once (their seams read the run's mods each frame: the HUD's draw, the boot movies' skip); gameplay mods apply from the next race (the race's constants are made as it's set up; `unlocks` and `cheats` change the career at once while the front end is up, and the race reads it as it starts). A `--trace` run can't switch a gameplay mod on; a mod `--mod` named is on for the run whatever the file says (shown fixed). The window's title and the race's top-right label follow. (Until 2026-10-13 the tab was a tree, each pack's mods under it, folded with Left and Right.)

**Online tab** (`online_tab.rs`; [online.md](online.md), *The Online tab* and *New player walkthrough*): the `online` mod in the game, without a restart; with the mod on, the front end's main menu's Online item opens it too. *Play online with friends:* the room's state, **Host a game** (the signalling server run in the game and the room hosted through it, a short code made when there is no room), **Code for your friends** (what the others type, `XK4P@192.168.1.20`; Cross copies it to the clipboard), **Join a game** (Cross types the code on its row; Enter, or Start on the on-screen keys, joins), Leave, Name (empty: the save's profile's, shown). *Free ride together:* Invitation (one to us: Cross yes, Left no), Drop near (Left and Right pick a player, Cross drops near it), Bumping (a switch: [online.md](online.md), *Bumping*). *Lobby (debug):* the players and their round trips, Ready, Round (the host's pick, Left and Right step it), Played as (Quick Play or World Circuit), Start, the online panel; rows that aren't yours to press (the host's, or out of a room) are greyed with why. *Advanced:* the mod's options, typed or stepped as on the Mods tab, Host through the server above (a signalling server run apart), this PC's server's addresses. The keys as on the Display tab (Up, Down, Left, Right, Cross), so a pad does all of it; the overlay holds the pad while open, so nothing reaches the rider.

**Game tab** (`game_tab.rs`): *Game data* (installed, the disc image, or a dump, and where), *Verify the install* (every installed file read back and hashed against the install's manifest, on a thread, the row counting; a damaged file loses the install's `done`, so the next start's screen repairs it, rewriting only the damaged files), *Choose another disc image (install again)* (clears `[game]`: the first-run screen at the next start; an install already in the offered folder is kept and only checked), *Memory card* (the run's card file, [above](#where-it-is), or none; Cross opens its folder in the system's file browser). *Check for updates at start* (`[updates] check`) and *Check for updates now* (looks at once, the row saying what it found; a newer release is offered once the overlay is closed), [updates.md](updates.md).

**The first run's hint** (`ui/overlay/hint.rs`): on a run that reads a settings file which doesn't exist yet (a first run: nothing saved), the front end shows one line in the overlay's look at the window's bottom left, "Play online with friends: Press F1 (pad: hold L3, press Select) and open the Online tab...", while its screens are drawn and the overlay is shut; it goes for the run once the overlay opens, and for good once a setting is saved (the file then exists). Never where the overlay doesn't open (`--screenshot`, `--frames`, `--trace` runs, `--no-settings`).

**Debug tab:** *No debug drawing (the game's picture)*, then the switches: in the world the race line, the AI lines, the splines, the bones; on the screen the ride readouts, the FPS readout, the frame-time graph. All off by default and live. The readout (FPS, the mean frame time and the longest frame of the last second, four times a second) and the graph (the last 240 frames' real times as bars, green to 16.7 ms, yellow to 33.3, red past; lines at 16.7 and 33.3 ms; clipped at 50 ms) sit at the window's bottom left on the overlay's camera, at the window's resolution over everything, so the render scale and fill-window don't touch them; the camera is active while the overlay is open or either is on. The graph is one 240 × 80 image rewritten each frame it's shown. Times are real time: the inspection freeze and slow motion show as the frames they are. A `--debug` drawing is on for the run (shown on); switching it in the tab clears the flag, as a display value does.

A change is saved at once (`Settings::save`, the footer says where; a run with no file says it isn't saved), put on the window (`display::apply_primary`) and on the run's mods (`Args::mods`).

**Never in the faithful runs.** A `--trace`, `--screenshot` or `--frames` run doesn't open it (F1 does nothing) unless asked: `--overlay display`, `--overlay mods`, `--overlay online`, `--overlay game`, `--overlay debug` or `--overlay overlay` opens it
 from the start on that tab (for pictures of it), and `SSX3_OVERLAY_KEYS=frame:key,…` presses its keys at those frames (`open`, `close`, `toggle`, `up`, `down`, `left`, `right`, `confirm`, `back`, `tab`, `prevtab`), a tool's, for checking it. Test it with `--settings <scratch file>`, never the real one:

```text
SSX3_OVERLAY_KEYS=20:open,30:tab,35:down,40:confirm,50:close ssx3-game --frontend --settings scratch/s.toml --screenshot out.png --frames 80
```

**Drawing.** Its own `Camera2d` (order 2000, after the screen's mask at 1000, on render layer 30, active only while open) with the root node targeted at it; the camera is `Hdr` so its picture is its own (cleared to transparent and alpha-blended over the window: sharing the game's cameras' picture, the front end's mask camera went on showing the overlay's last picture after it closed, and the dim was drawn again each frame over the last until the game went black behind it). The UI's blending leaves that picture premultiplied, so it goes onto the window with premultiplied blending. The panel is opaque: at 0.97 the race showed through it faintly, which the black behind it had hidden before; the dim is half. The mask camera is marked `IsDefaultUiCamera` so the game's UI stays on it. Sizes are in `vmin`, so it scales with the window. Bevy's default font: the game's fonts are bitmaps the HUD draws itself.

## Motion between ticks

`display.motion` (`--motion smooth|tick`; the overlay's Display tab, *Motion*): how a picture drawn between two of the logic's 60 Hz ticks shows what moves. The logic ticks in `FixedUpdate` at 60 Hz whatever the frame rate (*Cap and logic* above); the fixed clock's overstep is the frame's place between the last tick and the next.

- **`smooth`** (the default): what moves is drawn between its last two ticks by the overstep, so a 120–240 Hz display shows that many distinct pictures; the picture runs a tick (16.7 ms) behind the logic.
- **`tick`**: the PS2's: each tick's state drawn as it stands, nothing blended, the riders and the cameras included; above 60 fps a tick's picture is shown again until the next. A `--trace`, `--screenshot` or `--frames` run uses it unless `--motion` or `--settings` says otherwise, so a render depends on the ticks alone, not on the machine's frame times (the overstep at the captured frame).

With `smooth`:

- **Blended:** the riders racing and their boards (`ride.rs`, `place_visuals`: the place lerped, the drawn frame slerped, the lean and brake inputs lerped and the anims run on by the overstep, `sync_clips`), the race's cameras (`chase_camera`; `views.rs`, `place_views`, the second view's; from `cam_prev`), and with them what reads the drawn place (the ribbons' newest sections, `render/in_view.rs`'s view, the inspection camera's target); and through `smooth.rs` the scripts' animated objects (their tracks), instances knocked, held, following, on splines or magnets, their copies, and the pieces of a shattered instance (`crate::world`: `ScriptObject`, `ScriptInstance`, `ScriptCopy`, `Piece`); a rider and its board while a cinematic drives it (`ride.cine.acting`), a lost board. Places lerped, turns slerped the short way, scales lerped.
- **Not blended across a jump:** a move of more than 4 m or a turn of more than 2 rad in a tick, more than three ticks between two frames (a hitch, a replay's seek), a transform set with no tick between (a placing of the port's own), a rider or board entering or leaving a cinematic. After two or three ticks in one frame the tick before the last is taken on the line from the last frame's. A camera whose eye or look-at moved more than 4 m in a tick is drawn where it is (`smooth::camera_alpha`); the cuts the ride knows already reset `cam_prev`.
- **Not blended:** the particles (sprays, sparks, snow, splashes, the scripts' emitters: an emitter keeps no particles, each frame's are walked anew from its clock, births drawing new seeds, so a sprite has nothing to blend from; their emitters follow the riders' tick places), the board trails' and ribbons' strips (made a segment a tick from the ticks' poses; what the newest pose placed is moved with the drawn model, `fx/ribbon.rs` `record_follow`: the wake's and the board ribbon's newest section, the hands' and air ribbons by the hips' 0.7 all along and their newest the rest, the trick boost's ghosts whole, so a ribbon starts at the drawn board and hands, not up to a tick's travel ahead of them over the board), the flag grids, the crowds' flipbooks and the scrolling textures (meshes and materials stepped a tick at a time), a camera's field of view and the replay's and cinematics' zooms, the riders' racing poses (the race's own blend), the inspection camera (the port's, by the real clock).

**How.** Every drawing system blends by `display::Blend` (`alpha()`: the overstep's fraction, or 1 with `tick`; `since_tick()`: the overstep, or 0). `smooth.rs`'s `blend`, after `Update` has written each tracked transform from the ticks' state, keeps it as the entity's `cur` (`smooth::Track`) (and the one before as `prev`, when a tick came between) and writes `prev` to `cur` by the overstep to the `Transform`; `restore`, at the next frame's start, puts `cur` back, and the drawn `GlobalTransform`s of it and its descendants (`G · drawn⁻¹ · cur`), so the ticks and `Update` see what they would with `tick`: the cinematic's actor tick (`crate::nis::actors_tick`) reads the riders' drawn bones, and the blend would otherwise feed a tick. Pause, the race's flow holding the riders and the inspection freeze need nothing: a tick that changes nothing leaves `prev` at `cur`, and a frozen clock keeps the overstep. `SSX3_SMOOTH_LOG=1` logs each frame's tick count and racer 0's drawn root (with `tick` too), the ticks run, overstep, the count blended, the fastest mover's drawn place, the blend's time and the camera cuts.

**Cost.** On BAM's race (`--ride 8`) about 200–330 transforms blended a frame, on Metro City's intro about 1,150 (with the riders the cinematic drives); `smooth.rs`'s two systems about 0.35 ms a frame in a release build (median; 0.6 ms at the 95th percentile, `SSX3_SMOOTH_LOG`'s times), and the blended entities' transforms propagated each frame. A tracked entity is one whose transform has changed since its spawn (`smooth::Track`, put on at its first move), so the still world costs only the walk over it.

## The render scale

What the game draws in its frame (the 3D, every pass on it, the riders and effects, the letterbox, the HUD, the front end, the loading screens) is drawn at the scale's resolution and then put on the display's place in the window (`crates/ssx3-game/src/render/present.rs`). The window's black bars, the mods label and the settings overlay stay at the window's resolution.

| Value | Drawn into | Shown with |
|---|---|---|
| `1.0` (default) | the window itself, as before: no extra image, no copy | — |
| another number (0.5, 0.75, 1.5, 2.0, …) | an image the display's size in the window × the scale (at most 8192 a side) | linear filtering (above 1.0, supersampling: smoother edges) |
| `authentic` | the PS2's frame buffer: 512 wide, 512 high (mode 1's band of it, 384), stretched onto the display's 4:3 or 16:9, one sample a pixel (no MSAA, as the GS draws: the passes' depth tests and the lens's read-back see each pixel's own) | nearest texel: the game's pixels, blocky |

Every camera of the game's on the window (order below 999) is moved onto one image (`present::Frame`) and shares it as it shared the window: the views' viewports, the second player's view and the 640 × 480 spaces are set in the image's pixels, and a camera of the port's own (order 999, before the screen's mask) draws the image opaque over the display's place. The 3D projections take the aspect as shown when the image's pixels aren't square (`projection::Clipped::pixel_aspect`: 512 × 512 shown at 4:3). The scale is read each frame: a change in the overlay shows at once, and a resized window gets a new image the same frame. The viewers (`--follow`, `--anim`) are scaled too, over the whole window.

The screen's mask (the black around the display, order 1000) draws into a picture of its own (HDR), cleared each frame and blended over the window, as the settings overlay does: sharing the presenting camera's picture uncleared, it laid that camera's last picture over the front end and the loading screens (which composite in another space, so into another picture) once the scale went back to 1.0, and the picture froze while the game went on.
