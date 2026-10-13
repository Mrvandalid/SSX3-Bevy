# Mods

The port is the game's behaviour ([AGENTS.md](../AGENTS.md), *the rule*). A **mod** is the one sanctioned exception: a change that knowingly differs from the game, for an experiment or an improvement, named in a catalogue and switched on only by asking for it. With no mod on, the port is exactly what it would be without this machinery, and every check of faithfulness (the reference traces, the literals, `ride-sim`, `ride-trace`) runs that way.

Mods are not deviations. [deviations.md](deviations.md) lists stand-ins the port still has and means to remove; a mod is a choice, kept on purpose, and never listed there.

## Using them

```text
ssx3-game --ride 8 --mod no-hud,low-gravity
ssx3-game --mod list
```

`--mod` takes a comma-separated list of mods and packs and may be given more than once. The settings file's `mods` list ([settings.md](settings.md)) joins them: a player's mods kept from run to run, which the settings overlay (F1 or L3 + Select, [settings.md](settings.md)) switches on and off (presentation mods at once, gameplay mods from the next race) (a `--trace`, `--screenshot` or `--frames` run ignores the file unless `--settings` names it). A modded run says so: in the window's title, at the window's top right, in the log (`mods on: …`), and as the first line of a `--ride-log` CSV (`# mods: …`; a faithful run's log has no such line).

## Kinds

Each mod is one of two kinds, which decides where it may run:

| Kind | May change | Runs with `--trace` | Its rides are evidence about the game |
|---|---|---|---|
| presentation | what is drawn or heard, never what a tick does | yes | yes, as far as the ticks go |
| gameplay | what a tick does: the physics, the rules, the AI | no (`--trace` refuses it) | no |

A presentation mod that turns out to change a tick (a draw that feeds the ticks, as the riders' level of detail does, `in_view.rs`) is a gameplay mod.

## The catalogue

| Name | Kind | What it does | Where |
|---|---|---|---|
| `no-hud` | presentation | The race HUD isn't drawn (the clock, the place, the meter, the trick names); the menus and the screens before and after the race still show. For clean pictures of the riders and their effects. | `ssx3-game` `hud.rs`, `draw` |
| `skip-movies` | presentation | Start or Cross skips every boot movie, the EA logo and THX as well as the intro (the game lets only the intro be skipped). | `ssx3-game` `frontend.rs`, `tick`: `Boot::skip_any` |
| `fill-window` | presentation | The 3D fills the whole window whatever its shape and the Widescreen option, with no black bars: widened (or narrowed) at the mode's vertical angle (Hor+; the mode's projection scales kept). The 2D keeps its shape (no stretch): the HUD's 640 × 480 space at its own aspect, centred (`Display::space`: 480 × the window's aspect wide; on a window narrower than 4:3, higher), each HUD element moved with the edge of the screen it belongs to by its anchor's x (`Quad::anchor`, the layout record's; `screen::edge_shift`: left of 256 with the left edge, right of 384 with the right, centred ones stay; in split screen by each half's own edges), so the text and circles stay round. The race's overlays (the pause menu, the results) stay 4:3 in the middle, black at the sides while one spans the whole frame (`hud.rs`, `side_bars`); a cinematic's movie 4:3 on its black backdrop; the front end, its movies and the loading screens 4:3 in the middle of the window, their camera's black clear at the sides (`Display::picture`). The cinematics' letterbox as the mode makes it. | `ssx3-game` `screen.rs`, `update_screen`: `Display::filling`; `fit_2d`, `fit_frame`; `hud.rs`, `draw`; `views.rs`, the second view's picture |
| `low-gravity` | gameplay | Half the gravity in the air, rising and falling alike: longer, higher jumps. | `ssx3_mods::ModSet::tuning`, used by `ride.rs`'s `setup` |

## Packs

A **pack** is a named list of mods and other packs (`Member::Mod`, `Member::Pack`), switched on together by its name (`--mod qol`, mixed freely with mods: `--mod qol,no-hud`). It is only a shorthand: each of its mods is on as if named, with its own kind, so a pack holding a gameplay mod is refused by `--trace` like that mod, and a modded run's label lists the mods, not the pack. Packs live beside the catalogue in `ssx3-mods` (`Pack`: name, summary, members; `Pack::mods` follows the packs it holds, and a test keeps any pack from holding itself); `--mod list` lists them after the mods.

| Pack | Members | What it is for |
|---|---|---|
| `qol` | `skip-movies` | Quality of life: conveniences that leave the riding and the rules alone. Only presentation mods belong here. |
| `res` | `fill-window` | Resolution: the picture made for any window and display. Presentation mods only. |

## Where the code goes

- **`crates/ssx3-mods`** (plain Rust, in the default build and tests): the catalogue (`Mod`: name, summary, kind), the set a run asks for (`ModSet`: parsing, `on`, `gameplay`), and what a gameplay mod changes that needs no Bevy, such as the board's constants (`ModSet::tuning`, which is `Tuning::default()` with none on). It depends on `ssx3-ride`; `ssx3-ride` never depends on it, so the riding crate, its tests and its tools stay the game's.
- **`crates/ssx3-game/src/mods.rs`**: the game's side: `mods::on(&args, Mod::X)` for a seam to ask, and the modded run's label. The mods themselves act at **seams**: named, small checks in the game's code that do nothing when the mod is off.

Seams so far:

| Seam | Where | Used by |
|---|---|---|
| The board's constants as the race is made | `ride.rs`, `setup`: `Race::new(…, args.mods.tuning(), …)` | `low-gravity` |
| The race HUD's draw | `hud.rs`, `draw` | `no-hud` |
| The boot movies' skip | `frontend.rs`, `tick`: `Boot::skip_any`, read by `Boot::tick` | `skip-movies` |
| The display's shape in the window | `screen.rs`, `update_screen`: `Display::filling` | `fill-window` |
| The 2D spaces' shape on the display | `screen.rs`: `Display::space`, `Display::picture`, `edge_shift` (nothing when `Display::fill` is off); `hud.rs`, `draw` | `fill-window` |

## Adding a mod

1. Add it to `Mod` in `crates/ssx3-mods/src/lib.rs`: the variant, `ALL`, its `name`, `summary` and `kind`.
2. Put its change where its kind says. Pure data (constants, rules tables) goes in `ssx3-mods`, with a test that it changes only what it says. Drawing, the camera, the HUD or sound go in `ssx3-game`, behind `mods::on`.
3. Reuse a seam, or add one. A seam is a check at one place that leaves the faithful path untouched when the mod is off. Don't patch the game's code around a mod, and don't put a mod's logic inside the faithful functions: it would ride along with every audit of that code.
4. Add it to the catalogue above, with its seam.
5. Check that the guard still holds: `ModSet::default()` is faithful and its `tuning()` is `Tuning::default()` (`no_mod_is_the_game`), and the reference traces pass unchanged.

Rules:
- A mod is never on by default, in a test other than its own, or in `ride-sim`, `ride-trace` and `tests/traces.rs`.
- A mod's constants are its own, not the game's. They live in `ssx3-mods`, which the literals test doesn't check. Never write a mod's value into `ssx3-ride`.
- A gameplay mod's rides, traces and logs are never evidence about the game: don't tune the port against them.

## Ideas, not yet made

- **The constants from a file.** A gameplay mod reading a `Tuning` (and `TrickTuning`) from a file, for physics experiments without a rebuild.
- **Hooks in the race.** Some gameplay mods will need logic, not constants: a few named hooks in `ssx3-ride` (a rules struct whose default is the game's), added when such a mod needs one.
- **Asset overlays.** A `mods/` folder whose files (textures, models, sounds, music) take precedence over `extracted/`, for content mods. The formats are in [formats/](formats/). Mod assets are distributed apart from the repository, like the disc's.
- **Scripts.** Course mods through the game's own script VM (`ssx3-script`), once there is a way to write its bytecode.
