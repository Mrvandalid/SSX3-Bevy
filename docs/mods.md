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
| `fine-terrain` | presentation | The terrain's patches tessellated finer near the camera than the game's grids ([below](#fine-terrain)): the same surfaces sampled more often, so outlines are smoother and the board trails' grooves show on concave snow (halfpipe walls, gullies), where the game's coarse triangles lie above the surface the board rides and hide them. Options: detail, fade distance. | `ssx3_mods::fine_terrain`; `ssx3-game` `tess.rs`, `tessellate` |

## Packs

A **pack** is a named list of mods and other packs (`Member::Mod`, `Member::Pack`), switched on together by its name (`--mod qol`, mixed freely with mods: `--mod qol,no-hud`). It is only a shorthand: each of its mods is on as if named, with its own kind, so a pack holding a gameplay mod is refused by `--trace` like that mod, and a modded run's label lists the mods, not the pack. Packs live beside the catalogue in `ssx3-mods` (`Pack`: name, summary, members; `Pack::mods` follows the packs it holds, and a test keeps any pack from holding itself); `--mod list` lists them after the mods.

| Pack | Members | What it is for |
|---|---|---|
| `qol` | `skip-movies` | Quality of life: conveniences that leave the riding and the rules alone. Only presentation mods belong here. |
| `res` | `fill-window` | Resolution: the picture made for any window and display. Presentation mods only. |
| `visual` | `fine-terrain` | Visual: the game's pictures drawn more finely, nothing new in them (no new effects, shapes or colours). Presentation mods only. |

`fine-terrain` stays out of `res`: `res` fits the picture to the window, which any display wants, while finer terrain costs vertices and memory a weak machine may not have to spare (a few MB more at 4×, about 10 at 8×, and little frame time on a desktop GPU) and is a matter of taste. Someone who wants both turns on `res,visual`.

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
| A terrain patch's grid as the camera moves | `tess.rs`, `tessellate`: `FineTerrain::lod` over `Lod::of` (the cells built from `FineCache`, which holds nothing with the mod off) | `fine-terrain` |

## Options

A mod may declare options of its own (`Mod::options` in `ssx3-mods`: a key, a label, a line of what it does, a unit, the values, a default). An option's values are a list (`OptionKind::Choice`, the overlay stepping through them, wrapping) or a range (`OptionKind::Range`, stepped by its step, held to its ends; the file may give any number in it). A run's values are `ssx3_mods::Options` (`Args::mod_options`), the settings file's `[mods.options.<mod>]` ([settings.md](settings.md)); one not given is its default, and setting the default removes it, so a file of defaults reads back as the defaults. A seam reads them with `args.mod_options.get(Mod::X, "key")` (a key the mod doesn't declare panics: a seam asks only for its own). The overlay's Mods tab shows a mod's options in its settings area, on or off (the values are kept for when it's on; Left and Right change them, Enter steps on); a presentation mod's apply at once, a gameplay mod's from the next race. Options only shape a mod that is on, and none is ever read by a faithful run (a `--screenshot`, `--frames` or `--trace` run reads the file only when `--settings` names one). There is no flag for them: a tool run that wants them names a settings file.

| Mod | Option | Values | Default |
|---|---|---|---|
| `fine-terrain` | `detail` | 1, 2, 4, 8 (× the game's grid steps; 1 is the game's grids) | 4 |
| `fine-terrain` | `fade` | 50–400 m, by 25 in the overlay | 100 |

## fine-terrain

**What the board rides.** Terrain has no collision blocks (kind 12 holds the instances' hulls and sphere trees, [formats/world.md](formats/world.md) §9). The riding code collides with the patches themselves: each patch as a fixed grid of 9 × 9 quads (10 × 10 points of the Bézier surface, each quad cut in two, flat normals; `patch_segment_hit` `0x32B1A8`, `ssx3_ride::collide::PATCH_CELLS`), whatever the camera, and the ground probe's and the touchdown's hits are then moved onto the **curved patch itself** by four Newton steps (`0x32E468`, `collide::ray_patch`; in the RAM snapshots every ground hit lies on the Bézier patch within 0.03 cm). So the board, and the trail laid under it (`ssx3_fx::trail`, from the ground point), sit on the true surface, not on any grid. The drawn terrain is the game's grids, 4, 6 or 8 vertices an edge (3 to 7 steps, coarser than the collision's 9), chosen per edge by distance (`Lod::of`). On a concave curve a grid's triangles are chords above the surface; the trail's footprint, on the surface, fails its GEQUAL depth test against them, and the groove isn't drawn (the game does the same: checked in PCSX2). The error falls with the square of the steps, so the mod aims for at least the collision's 9 steps near the rider: 2× gives 14 on a near patch (the game's 8 vertices, 7 steps, each cut in two), 4× 28.

**How.** One seam, where the port picks a patch's grid each frame (`tess.rs`, `tessellate`): the game's choice `Lod::of(patch, eye)` is taken, then each edge whose two corners' root-mean-square distance from the eye is within the fade distance gets `(n − 1) × detail + 1` vertices for the game's `n`, so the game's vertices are among the finer ones (`ssx3_mods::fine_terrain::FineTerrain::lod`). The test is per edge on the edge's own corners, as the game's choice is, so two patches sharing an edge agree on it and no crack opens where the detail changes. A patch none of whose edges is scaled is the game's own grid, tessellated by `ssx3_formats::world::mesh` as without the mod: beyond the fade the terrain is exactly the game's. A finer patch is tessellated by `fine_terrain::tessellate_patch`: each vertex the patch's point at its (u, v) (Horner on the power-basis coefficients; the vertex caches' summing order matters only to the game's grids), the texture's and lightmap's coordinates bilinear between the corners' as the game's grids take them (`Patch::uv`, `Patch::lightmap_uv`), the normal (∂P/∂u × ∂P/∂v) for the environment pass's groups. A patch whose edges agree is an n × n grid cut as the game cuts its grids (from (i, j + 1) to (i + 1, j)); one whose edges differ is the inside of its largest edge's grid joined to each edge's vertices by a strip that takes the two lines in order of their parameters (the game's mixed patch, generalised from its fixed 8 × 8 inside). The terrain has no vertex colours (its light is the lightmap), so the look is the game's, sampled finer. The riders' shadow overlays redraw the patches at the same counts from the same cache (`shadow.rs`), so their depths stay the terrain's.

**Cost.** A finer patch is tessellated once when its counts change and kept while they last (`tess::FineCache`, by patch, counts and normals; an entry goes when no view draws the patch at those counts), and a cell built again copies the cached patches rather than evaluating them; the cells stay `DynamicMesh`es rebuilt only when a patch's counts change, as without the mod. Snow Jam, `--ride 8 --auto`, vsync off, 6,000 frames (2026-10-13; frame times from `SSX3_FPS`, which logs each second's worst frame as well; `SSX3_TESS=1` logs each rebuild's cells, the cached patches and vertices, and its time):

| Detail (fade 100 m) | Median frame | Worst frame in the race | Rebuild, mean / max | Cached vertices at most | Peak working set |
|---|---|---|---|---|---|
| off | 7.31 ms | 14.3 ms | 0.11 / 0.31 ms | — | 1,704 MB |
| 2× | 7.59 ms | 14.0 ms | 0.15 / 0.52 ms | 11,028 | 1,708 MB |
| 4× | 7.59 ms | 15.4 ms | 0.19 / 0.79 ms | 41,484 | 1,705 MB |
| 8× | 7.75 ms | 15.6 ms | 0.35 / 1.85 ms | 160,546 | 1,731 MB |

No streaming hitch: the worst frames past the race's start (its one load, about 0.6 s, with the mod or without) stay under 16 ms at every detail, so the tessellation runs in the frame rather than off it. A long fade costs more: at 400 m and 8× the near terrain is several hundred thousand vertices.

**Checks** (`--trace` replays, the game's ride, so off and on are the same ticks): Snow Jam, `snowjam-zoe-14.csv --trace-at 3000`, a gully's wall at tick 3112: off, no groove behind the rider; on at 2× and 4×, the groove all along the wall. Intimidator, `intimidator-zoe-race.csv --trace-at 3700` (location 32), along a pipe's wall: a gentler curve, where the groove shows either way; the wall's outline is smoother with the mod.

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
- **More options.** An option of another kind (a switch, a colour) when a mod needs one; a `--mod-option` flag if tool runs need options without a settings file.
- **Asset overlays.** A `mods/` folder whose files (textures, models, sounds, music) take precedence over `extracted/`, for content mods. The formats are in [formats/](formats/). Mod assets are distributed apart from the repository, like the disc's.
- **Scripts.** Course mods through the game's own script VM (`ssx3-script`), once there is a way to write its bytecode.
