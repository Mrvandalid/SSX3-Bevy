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
| `hd-textures` | presentation | A third-party HD texture pack ([below](#hd-textures)) drawn in place of the PS2 textures its mapping covers: the riders, the boards, the world's textures, the menus' and loading screens' pictures, some effects. Each HD image is brought to the values the PS2 texture's draw expects, made off the frame as it comes into view, and held to a memory budget. Options: the pack's folder, ambiguous matches, the budget. | `ssx3_mods::hd_textures`; `ssx3-game` `hd.rs`, `hd::add` at each upload |
| `soft-seams` | presentation | Where two terrain patches with different textures meet, each fades into the other's texture over a band along the edge, and into the diagonal neighbour's at a corner ([below](#soft-seams)): a gradient instead of the hard line the game draws (43% of the edges two patches share change texture, mostly snow meeting snow). Options: the band's width, snow only. | `ssx3_mods::soft_seams`; `ssx3-game` `soft_seams.rs`, `soft_seams.wgsl` |

## Packs

A **pack** is a named list of mods and other packs (`Member::Mod`, `Member::Pack`), switched on together by its name (`--mod qol`, mixed freely with mods: `--mod qol,no-hud`). It is only a shorthand: each of its mods is on as if named, with its own kind, so a pack holding a gameplay mod is refused by `--trace` like that mod, and a modded run's label lists the mods, not the pack. Packs live beside the catalogue in `ssx3-mods` (`Pack`: name, summary, members; `Pack::mods` follows the packs it holds, and a test keeps any pack from holding itself); `--mod list` lists them after the mods.

| Pack | Members | What it is for |
|---|---|---|
| `qol` | `skip-movies` | Quality of life: conveniences that leave the riding and the rules alone. Only presentation mods belong here. |
| `res` | `fill-window` | Resolution: the picture made for any window and display. Presentation mods only. |
| `visual` | `fine-terrain`, `hd-textures` | Visual: the game's pictures drawn more finely, nothing new in them (no new effects, shapes or colours). Presentation mods only. |

`soft-seams` stays out of `visual`: it draws something the game never does (two textures mixed where the game shows one or the other), a new look rather than the game's drawn more finely.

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
| A PS2 texture's upload | `hd::add` (`hd::add_effect` for the effects' passes; `canvas::image_keyed`, `canvas::ssh_images` for the 2D): `images.add` and one flag read with the mod off. Its uses: the world's materials' `lod.z`, `lod.w` (0 without it) added to the GS's level in `gs_model.wgsl`, `gs_terrain.wgsl`, `gs_terrain_shadow.wgsl` and `gs_layer7`; the 2D sprites' rectangles through `canvas::texel_rect` (`hd::texel_scale`, 1 without it) | `hd-textures` |
| A terrain texel as the patch's first pass samples it | `gs_terrain.wgsl`, `gs_terrain_shadow.wgsl`: `soft_seams(…)` (`soft_seams.wgsl`), which returns the texel as it is while the table's first word is 0 (the mod off: the table is then 16 bytes of zeros and the arrays the fallback image, never read); the vertices' patch index passed on to the fragment (`PATCH_INDEX`); the shadow overlays' meshes carry it only with the mod on (`shadow.rs`) | `soft-seams` |
| An image put in place by `hd-textures` | `hd::HdSet`, `hd::Touched::swapped`, read by `soft_seams::follow_hd` | `soft-seams` |

## Options

A mod may declare options of its own (`Mod::options` in `ssx3-mods`: a key, a label, a line of what it does, a unit, the values, a default). An option's values are a list (`OptionKind::Choice`, the overlay stepping through them, wrapping) or a range (`OptionKind::Range`, stepped by its step, held to its ends; the file may give any number in it). A run's values are `ssx3_mods::Options` (`Args::mod_options`), the settings file's `[mods.options.<mod>]` ([settings.md](settings.md)); one not given is its default, and setting the default removes it, so a file of defaults reads back as the defaults. A seam reads them with `args.mod_options.get(Mod::X, "key")` (a key the mod doesn't declare panics: a seam asks only for its own). The overlay's Mods tab shows a mod's options in its settings area, on or off (the values are kept for when it's on; Left and Right change them, Enter steps on); a presentation mod's apply at once, a gameplay mod's from the next race. Options only shape a mod that is on, and none is ever read by a faithful run (a `--screenshot`, `--frames` or `--trace` run reads the file only when `--settings` names one). There is no flag for them: a tool run that wants them names a settings file.

| Mod | Option | Values | Default |
|---|---|---|---|
| `fine-terrain` | `detail` | 1, 2, 4, 8 (× the game's grid steps; 1 is the game's grids) | 4 |
| `fine-terrain` | `fade` | 50–400 m, by 25 in the overlay | 100 |
| `hd-textures` | `pack` | the pack's folder, a text (the overlay shows it; the file sets it): relative to the working directory, else beside `extracted/` | `ssx3-hd-textures` |
| `hd-textures` | `use_pack` | a switch: use the HD pack's textures; off uses only your own ([overrides](#overrides-your-own-textures)), the PS2's elsewhere | on |
| `hd-textures` | `overrides` | the player's own textures' folder, a text like `pack` ([below](#overrides-your-own-textures)) | `textures-override` |
| `hd-textures` | `ambiguous` | a switch: also use the best DDS of an ambiguous match | on |
| `hd-textures` | `snow` | a switch: use the pack's snow (its category Snow; [below](#snow)) | on |
| `hd-textures` | `budget` | 256–8192 MB, by 256: the HD images' memory at most | 2048 |
| `soft-seams` | `width` | 5–50% of the patch, by 5: how far the neighbour's texture fades in (half at the edge, gone at this distance; 50%: to the patch's middle) | 25 |
| `soft-seams` | `snow_only` | a switch: only snow fades into snow ([below](#which-textures-are-snow)) | on |

Besides numbers (`OptionKind::Choice`, `OptionKind::Range`) an option may be a switch (`OptionKind::Switch`: 1 or 0, `true` or `false` in the file, on and off in the overlay) or a text (`OptionKind::Text { default }`, kept apart in `Options::text`, `Options::set_text`; the overlay shows it and leaves it to the file).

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

## hd-textures

A presentation mod that draws a third-party HD texture pack in place of the PS2 textures (the mod itself: [below](#the-mod)). The packs made for SSX 3 are **Dolphin (GameCube) replacement packs**: a folder of DDS files named `tex1_<w>x<h>[_m]_<texhash>[_<tluthash>]_<fmt>[_arb].dds` (the GameCube texture's size, `m` when it has mipmap levels, the xxhash64 of the GameCube texture's data and of its palette, the GX format: 14 CMPR, 5 RGB5A3, 9 C8, 8 C4, 6 RGBA8, 4 RGB565). The hash is of GameCube data, which the PS2's can't give, so the pack is matched to the PS2 textures by content, once, by a tool, and the mod reads the tool's mapping. A pack and anything made from it (the mapping, the review files, any pictures) stay in the pack's own folder, never in the repository; `ssx3-hd-textures/` at the checkout's root is gitignored for it.

**The tool.** `ssx3-extract hd-match <pack dir> <extracted> <pack dir>/ssx3-port-mapping.toml [--pairs <dir>]` (`crates/ssx3-extract/src/hd_match.rs`):

1. Every PS2 texture the port can draw, decoded to RGBA at its own size with its palette, alpha scaled from the GS's 0–0x80 (`ssh::decode`, `world::texture::decode`): every `.ssh` under `extracted/` (the riders' parts, boards, icons and rewards, the HUD, the front end, the loading screens, effects, particles, the crowd), the world's textures and lightmaps (`bam.ssb`, by resource id, the last block of an id kept as `World::load` keeps it), and the fonts' atlases. Identical images (same size and pixels) are one candidate.
2. Each DDS (BC1/2/3/7, legacy or DX10 header, or 32-bit uncompressed; `bcdec_rs`) is decoded at its first level and area-averaged down to the size in its name. A coarse pass compares 16 × 16 thumbnails with every PS2 image of the same shape (any size: the PS2's may be larger or smaller); the best 12 are compared at the smaller of the two sizes.
3. The distance (`compare`): per texel the Oklab ΔE weighted by the smaller of the two alphas (a colour under transparency is never seen; the PS2 keeps black there, the GameCube white), plus the alpha difference; the **score** is the mean, the **worst** the largest over an 8 × 8 grid of cells. Two variants are tried and the better kept: the PS2 colours ×2 (**gain** 2: the GS's MODULATE reads 0x80 as 1.0, so the riders' textures are stored at half brightness and lit at up to 2×; the GameCube's are stored at full), and, for an opaque DDS, colour alone (**ps2_alpha**: the GameCube format had no alpha, while the PS2 keeps something else in it, the boards' gloss mask). Vertical flips were checked and aren't needed (2 of 5,076 liked better flipped, by noise).
4. A DDS matches its best candidate when the score is at most 0.04 with the worst cell at most 0.25 (sure), or at most 0.12 with the runner-up at least 1.5× as far and the worst cell at most 0.4 (by its lead: the pack's repainted logos and crisper skies differ in places); a near-flat DDS (detail, its mean distance from its own mean colour, under 0.03) further than its detail needs a 2× lead (the GameCube's flat lightmaps sit near many dark textures). It is **ambiguous** when the runner-up is within 1.2× (near-identical PS2 images, mostly snow). Each distinct PS2 image then takes the matched DDS that scores best on it, among the DDS whose best it is or ties with as a sure match, so a DDS between two near-identical images stands for both unless the other has a DDS of its own.
5. It writes the mapping, `<out>.review.txt` (the closest ambiguous calls and the nearest misses, by name and score) and `<out>.dds.csv` (every DDS's verdict, detail and two best candidates), and prints counts by the pack's category and by PS2 source. `--pairs <dir>` writes each DDS beside its best candidate (at the compared size, the gain applied) as PNG, for checking by eye; point it outside the repository. Decoding and matching run in parallel (rayon): about 30 s for the 5,076 DDS (4 GB) against 11,985 PS2 images.

**The key.** A PS2 texture's path under `extracted/`, `/`-separated and lower case, `#`, and the image's place in the file: `data/char/mactxp.big/mac_bord_c01.ssh#0` (the index in the shape file's directory), `data/worlds/bam.big/data/worlds/bam.ssb#tex/<rid>` and `#lm/<rid>` (the world's texture and lightmap resource ids, `World::textures` / `lightmaps`), `data/fonts/hudfont.sfn#atlas`. Every loader has the path it read and the image's index or id at hand (the riders' `TextureFiles::slot` finds the image in a file's list; `world.rs` `TextureCache::get` has the id), so the mod's lookup is one string and one hash-map probe per texture upload, at load time, not per draw.

**The mapping** (TOML; `version = 1`), one entry per PS2 image:

```toml
[textures]
"data/char/mactxp.big/mac_head_b01.ssh#0" = { dds = "textures/GXB/Riders Faces/tex1_128x128_….dds", gain = 2, ps2_alpha = false, score = 0.0123, worst = 0.0581, name = "head", size = [128, 128] }
```

`dds` is relative to the pack folder; `name` and `size` are the PS2 image's; `score` and `worst` let the mod (or a player's setting) leave out the weaker matches. What the mod has to do with an entry: decode the DDS (its own mipmap levels, not the PS2's), divide its colours by `gain` so they meet the PS2 pipeline's values, scale its alpha to the GS's 0–0x80 where the texture is drawn with raw values (`decode_raw`), keep the PS2 image's alpha (upscaled) when `ps2_alpha` is set, and sample it with the PS2 texture's UVs (they're normalised; the size only changes the sharpness). A texture with no entry stays the PS2's.

**This pack** ("SSX 3 HD Texture Pack (UHD-4K)", 5,076 DDS; run of 2026-10-13): 4,142 matched, 114 ambiguous, 820 unmatched; 6,291 of the 11,985 PS2 images (3,714 of 7,226 distinct) have a DDS. Matched or ambiguous by category: the riders' outfits 673 of 674, hair and equipment 1,209 of 1,241, accessories 131 of 144, and every face, glove, board and special; the icons 1,197 of 1,204; buildings 143 of 155, rock 100 of 104, snow 151 of 152, trees 38 of 41, vehicles 36 of 36, backgrounds 41 of 45, the menus 74 of 75; 704 of the world's 788 textures have a DDS. Checked by eye (`--pairs`) across the score range, including the matches by lead: no wrong match seen. The gaps:

- **Lightmaps** (664 DDS, 18 matched): the GameCube's lightmaps are its own (another tint and layout of their tiles; no structural correlation with the PS2's either), so nothing to map. The PS2's 623 lightmaps keep theirs.
- **The crowd** (`crwd.ssh`, 16 of 17 unmatched): the same figures, but the GameCube's frames don't line up with the PS2's (every candidate about 0.12).
- **Advertising** (13 of 34) and **Fixed Upscaled Textures with transparency** (31 of 122): repainted by the pack's author (crisp logos, smoothed frost) further than the thresholds allow; the review list holds the nearest.
- **Fonts** and most of **ARGB32 Uncompressed** (10 of 16): the GameCube's atlases are laid out differently; the PS2's fonts have no counterpart.
- **Lens Flare** (10 of 16), particles (5 of 22): additive textures whose colours or alpha the GameCube stores otherwise.

### The mod

`--mod hd-textures` (or the `visual` pack) with the pack at `ssx3-hd-textures/` (the option `pack`: relative to the working directory, else beside `extracted/`) and its mapping in it. Without a pack (or a mapping) the mod says so in the log and still takes the [overrides](#overrides-your-own-textures). Code: `ssx3_mods::hd_textures` (the mapping, the DDS and PNG files, the HD image made from them, the overrides' names; plain Rust, tested without the pack; `SSX3_HD_PACK=<pack>` adds a test that reads it), `ssx3-game` `hd.rs` (the seam, the loading, the memory). `SSX3_HD=1` logs each image put in place, the frames over 20 ms, and every 2 s the slots, the HD images' memory and the mod's systems' time.

**Where the textures are swapped.** Every PS2 texture upload goes through `hd::add` (or `hd::add_effect`, `canvas::image_keyed`, `canvas::ssh_images`) with its key and how it is drawn (`hd::Use`): the world's textures and lightmaps (`world.rs`, `TextureCache::get`, which the terrain, the models, the flag-8 models, the sky and the unlit sprites share), the riders' parts and boards (`rider.rs`, `TextureFiles::upload`; the front end's rider views too), the world's particles and crowd (`world.rs`, `particle_art`, `ssh_images`), the HUD's, the front end's and the loading screens' shape files and pictures (`canvas.rs`, `hud.rs`, `frontend.rs`, `loadscreen.rs`), and the effects' (`lens`, `points`, `ribbon`, `snow`, `sparkle`, `splash`, `spray`, `trail`). Not swapped: the fonts' atlases (built from coverage; the pack has none of the PS2's), the loading indicator (from the executable), the movies. With the mod off `hd::add` is `images.add` after one flag read: no key built, nothing kept. Turning the mod on applies to what loads from then on (the next race or screen; the overlay says so); turning it off puts every PS2 image back at once.

**Loading and memory.** The PS2 image is added as always and noted (a copy, its key, its use); a key the mapping (or an override) has becomes a slot. A slot's HD image is made only once its texture is in view (a visible mesh's material, a sprite, a 2D shape; the flag-8 models while shown; the effects' at once, as no material shows them), on the async compute pool, off the frame: the file read and the image made there, 6 at a time, the most recently seen first. Finished images go in 8 MB a frame by `Assets::insert` under the PS2 image's handle, so every material, sprite and pass drawing it draws the HD one; the PS2 image shows until then. Bevy binds a material's images when it prepares it, so the materials drawing a swapped image are touched, 64 a frame (a terrain texture's 600 cells at once took a frame's time), the rest showing the PS2 image until their turn. The HD images' bytes count against the option `budget` (2 GB): past it, those out of view for 2 s go back to the PS2's (kept, so at once), longest out first, and an image that doesn't fit waits 2 s. A PS2 image dropped (another race) drops its slot.

**What the HD image needs to be drawn as the PS2's** (`hd_textures::prepare`):
- *The values the shaders expect.* The world's, the riders' and the effects' shaders read the GS's raw values (`decode_raw`: alpha 0x80 is 1.0; the alpha tests compare raw values), the 2D ones alpha 0–255 (`decode`). Where the site reads raw values and the PS2 image's alpha stays within 0x80, the DDS's alpha is scaled to 0–0x80 (as the matcher scaled the PS2's up); where it passes 0x80, the DDS's is taken as it is (the matcher compared them so).
- *The riders' half brightness:* `gain` 2 halves the DDS's colours.
- *The boards' gloss:* `ps2_alpha` keeps the PS2 image's alpha, bilinear to the DDS's size.
- *Palettes:* the PS2's are decoded at load; the DDS is true colour. *UV ranges, scrolling, animation:* the coordinates are normalised and the offsets are the materials', so the larger image covers the same space; a texture animated by swapping images is a slot per image.
- *Levels.* 4,344 of the pack's 5,076 DDS have no mipmap levels: the mod makes them by halving. The world's shaders pick the level by the GS's formula from the texture's K (`gs_lod`), which knows nothing of a larger image, so the materials hold the HD image's level offset, log2(HD width / PS2 width), in `lod.z` (`lod.w` for the environment map; `gs_model`, `gs_terrain`, `gs_terrain_shadow` and `gs_layer7` add it; 0 without the mod): far away the HD image's level is the size of the PS2's level, near it is finer; the HD chain stops at the PS2's smallest level's size, as the GS's clamp does. The riders', the effects' and the 2D's shaders let the GPU pick (trilinear over the full chain).
- *Samplers:* the PS2 image's address modes, linear filtering within and across levels. The world's keep the app's default sampler (one per image once stopped the terrain from drawing, `gs::raw_image`).
- *The 2D sprites* give their rectangles in texels: `canvas::texel_rect` scales them by the HD image's size over the PS2's (`hd::texel_scale`).
- *Compression.* A DDS needing none of these changes (no gain, no PS2 alpha, its alpha not rescaled), with its own full chain, on a GPU that samples BC, goes to the GPU as it is (BC1/2/3/7; sRGB for the 2D's); any other is decoded and changed on the CPU and uploaded uncompressed (RGBA8): rescaling a block-compressed texture would need a per-texture parameter in every shader that samples it (the flag-8 pass's vertices too). The pack's missing levels and the raw alpha send almost all of it the uncompressed way: a 128 × 128 PS2 texture with a 1536 × 1536 DDS is 12 MB in place (3 levels), with a 768 × 768 one 3 MB.

**Measured** (2026-10-14, RTX 5080, release, `--vsync off`, Snow Jam, `--ride 8 --auto`): mean frame 5.4–5.7 ms with the mod against 5.4–5.9 ms without (two runs each, 2,000 frames); the worst frame of the second in which the HD images first arrive (about 140, 700 MB, in the race's first 2 s) 14–16 ms against 9 ms; the rest of the race as without. 6,000 frames: 172 HD images, 838 MB counted; peak working set 2,034 MB against 1,709 MB, dedicated GPU memory 1,944 MB against 1,347 MB. With the budget at 256 MB the images out of view go back and come again as the course goes on (by frame 4,000: 171 made, 118 put back), with no hitch beyond the race's own. The mod's systems take about 0.3 ms a frame (mostly the visibility scan). (Some runs on this machine went at a steady 60 Hz whatever the vsync, mod on or off, when the window lost its place on the display; leave such runs out.)

**Checks** (renders, mod off and on at the same frame with `--fps-cap 60`): the riders up close (`--follow 8 --rider zoe`, `--anim zoe`): the outfits' and faces' detail, as bright as the PS2's; the boards: the pack's art (which differs in places: Zoe's deck has an SSX 3 logo the PS2's lacks) with the gloss kept; Snow Jam's trees (alpha-tested: the bark sharper, the edges as before), the snow, the mountains and the sky; Metro City's buildings, glass and signs at night; the front end (the title, the character select's silhouettes and buttons, the rider view), the sprites placed as before. The title screen shows the pack author's credit painted into the logo.

### Snow

Where the snow looks worse than the PS2's, it is the pack's art, not the mapping. The 39 ambiguous snow DDS each match their PS2 image in content (checked side by side: the same carves, ridges and tracks; the ambiguity is between PS2 variants nearly the same, any of which the DDS fits), and the full-size DDS have the PS2's fine grain painted out into smooth, smeared strokes, the flat areas flattened (`tex/292`'s DDS against the PS2 image at the same size, for one). On a halfpipe's wall that reads as streaks and blotches where the PS2's grain was even. The option `snow` (on by default, as the rest of the pack) leaves the pack's category Snow out (`Entry::snow`, the DDS's folder) and keeps the PS2's snow; the ambiguous matches stay on (they are right).

### Overrides: your own textures

The option `overrides` (default `textures-override/`, found as the pack is) names a folder of your own textures, each taking its PS2 texture's place ahead of the pack's (`hd_textures::Overrides`). Name a file after what `ssx3-extract` writes for the texture, at the same path:

| Texture | Extracted as | Override |
|---|---|---|
| a shape file's image | `extracted/DATA/CHAR/ALLEGTXP.BIG/arielle_alph_a01.ssh.alph.png` (`extract`) | `textures-override/DATA/CHAR/ALLEGTXP.BIG/arielle_alph_a01.ssh.alph.png` (or `.dds`; or the image's index in place of its name: `….ssh.0.png`) |
| a world texture | `tex_0042.png` (`ssx3-extract world-textures <bam.ssb> <dir>`) | `textures-override/world/tex_0042.png` |
| a lightmap | `lm_0042.png` | `textures-override/world/lm_0042.png` |

How to: extract the texture's PNG (or take it from `extracted/`), paint over it at any size (the coordinates are normalised: a larger image is sharper, nothing else), save it under the folder at the same relative path, and run with the mod on. Names match without case; a `.dds` wins over a `.png` of the same name. A PNG (any colour type) is uploaded uncompressed with its levels made by halving; a DDS (BC1, BC2, BC3, BC7, with or without levels, made where it has none) goes as it is when it needs no change. **Keep the extracted PNG's values:** colours as the PNG has them (the riders' are stored at half brightness and lit at up to 2×: paint them as dark as the extracted PNG, not as bright as they look in the game), and the alpha with the PNG's meaning (0–255 for 0–1; a board's alpha is its gloss mask, a tree's its cut-out); the mod scales the alpha to the GS's 0–0x80 where the game draws raw values, as for the pack. The folder is read when the mod first loads in a run (and again when the option names another).

**With an AI upscaler:** `tools/upscale_textures.sh` prepares world textures for any 4× upscaler and turns its results into overrides: a sky's eight wall panels as one panorama padded so its wrap is continuous (`sky-prep`, `sky-finish`: the wrap seam crossfaded, cut back into the panels), a tiling texture as 3×3 copies so its edges wrap (`tile-prep`, `tile-finish`), or one texture (`finish`). Each result is tone-matched (the original's colours and shading, resized, with only the upscale's detail above them: upscalers push contrast and saturation) and optionally blurred (a backdrop's depth of field: the skies were done at blur 2), with the original's alpha resized, since upscalers drop it.

## soft-seams

**What it changes.** The game draws each patch with its own texture and nothing of its neighbours', so where the texture changes the line between two patches shows (`ssx3-extract world-seams`, [formats/world.md](formats/world.md), *Seams between patches*: of 54,366 shared edges 43.4% change texture, nearly all snow meeting other snow, `tex/12` with 11, 13, 65, 66 …). Across 99% of those changes the two patches' corner UVs agree up to whole repeats: they share one continuous mapping, so the neighbour's texture sampled with the patch's own UVs lines up with the neighbour's own drawing of it. The mod mixes it in near the edge; nothing is remapped.

**The weights** (`ssx3_mods::soft_seams`; a fragment's (u, v) on its patch, w the option `width` as a fraction): `f(d) = ½ (1 − smoothstep(0, w, d))` of the distance to the nearer edge across u (`fu`) and across v (`fv`). The patch's own texel takes `(1 − fu)(1 − fv)`, the neighbour across the nearer u edge `fu (1 − fv)`, across the nearer v edge `(1 − fu) fv`, the diagonal neighbour at that corner `fu fv`. On a shared edge each side gives the same mix, half its own and half the other's, so the colour is continuous across the seam; at a corner where four patches meet each takes a quarter. The texels are the GS's integers (each sampled and rounded as the base texel is) and the mix is rounded back to them; only the colour is mixed: the alpha stays the patch's own, since it is the environment pass's mask (a neighbour's high alpha washed the kickers' faint shine out to white up to their edges, the look `9118910c` fixed); the lightmap pass, the environment pass and the rest are as without the mod.

**The neighbours** (`Around::find`, once per race): edges matched by their corners' positions to 2 cm (corners P00, P10, P01, P11; edges v = 0, u = 1, v = 1, u = 0), an edge shared by exactly two patches; a corner's diagonal neighbour where four patches meet, the patch's two edges there both shared, and one patch left over. On the disc's world: 30,644 patches, 108,732 edge and 73,146 corner neighbours. A neighbour fades in when the textures differ, neither patch is clamped (CLAMP_1: sampled past its edge the texture would repeat where the game's stops), the mapping continues (the UVs at the shared corners equal up to whole repeats), and, with `snow_only`, both textures are snow; any other neighbour gives its weight to the patch's own texel. Where patches meet at a T (an edge against two shorter ones) no neighbour is found and the seam stays.

### Which textures are snow

`is_snow`, from the texture's first level: its mean colour's lowest channel at least 96 of 255 and its saturation (the channels' spread over the highest) at most 0.25, bright and nearly grey; and at most 0.5% of its pixels coloured (channels more than 40 apart). The terrain's snow is white to pale blue (the lightmap shades it), with no coloured pixel at all (every snow texture measured: 0.0%); rock, ice, wood and the fences are darker or coloured. The second test (2026-10-14) keeps out the mostly white textures with markings, whose marks a neighbour faded into: the kickers' orange arrows bled onto their side walls (`tex/239`, `tex/378`, about 22% coloured). Before it, 254 of the 266 textures a patch can fade toward passed (the 12 that didn't, rock, ice and markings: 27, 94, 106, 210, 280, 307, 346, 437, 442, 445, 507, 543), and with `snow_only` 21,103 patches faded, without it 21,314.

### How it's drawn

`ssx3-game` `soft_seams.rs`; no material or draw call added. *No new vertex data:* the fragment's (u, v) comes from the lightmap coordinates the vertices already carry (`Patch::lightmap_uv` is `(x + v·w, y + u·h)` on the patch's lightmap rectangle, which the table holds), its patch from the index the terrain's vertices carry for the hidden test, so the game's grids and `fine-terrain`'s are covered alike. *The table* (a storage buffer every terrain material binds): on, the width, then per patch its lightmap rectangle and its eight neighbours' layers, then per layer its K and level count; written again in place (same size, no material touched) when the mod or an option changes. *The textures:* the 266 in texture arrays by size (128², 64², 128 × 64, 32²: four bindings), decoded from the world's blocks as the base textures are, each layer at its own size with its own levels (where a texture has fewer than its array, the rest are made by halving and never sampled), so the neighbour is sampled at the GS's level from its own K and level count, as the base texel is. 22 MB of GPU memory; built when the mod is first on in a race (130 ms, once). Arrays by size rather than one size for all: no texture is resampled, and the 64² and 32² ones don't take 128²'s memory.

**With `hd-textures`.** When that mod puts an image in place, or back, under a texture with a layer, the layer is made again from it (`follow_hd`): the image's smallest level at least the layer's size, averaged down to it, each level written over the layer on the GPU in place. The fade then shows the HD image's colours at the PS2 texture's resolution (the base texel stays the HD image's own). A block-compressed HD image (one that goes to the GPU as it is) keeps the PS2 layer; an image already in place when `soft-seams` is switched on mid-race shows its PS2 layer until it is next swapped.

**Cost** (2026-10-14, RTX 5080, release, Snow Jam `--ride 8 --auto --vsync off`, 6,000 frames, `SSX3_FPS`, two runs each): median frame 4.96–5.08 ms off, 5.17–5.39 ms on; the worst frame of each second after the start 12.1–12.4 ms either way. With the mod off the draw is the game's: the same pixels as before the mod (`--follow 8`, with and without models, compared pixel by pixel against the commit before it).

**Checks.** Snow Jam near the start, where `tex/66` meets 12, 11 and 65 (`--follow 8 --no-models --at -1356,-2280,-138 --look -1348,-2293,-153`): off, the streaked snow ends on a straight line; on, it fades into its neighbours over a quarter of the patch, the corners without a point; the same with `hd-textures`. A full race with the mod on (`--ride 8 --auto --frames 14000`) runs through.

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
- **More options.** An option of another kind (a colour) when a mod needs one; a text edited in the overlay; a `--mod-option` flag if tool runs need options without a settings file.
- **Asset overlays.** A `mods/` folder whose files (textures, models, sounds, music) take precedence over `extracted/`, for content mods. The formats are in [formats/](formats/). Mod assets are distributed apart from the repository, like the disc's.
- **Scripts.** Course mods through the game's own script VM (`ssx3-script`), once there is a way to write its bytecode.
