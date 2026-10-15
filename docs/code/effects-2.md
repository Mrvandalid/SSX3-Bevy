# Visual effects, second pass: constructors, destructors, wipes, the light points

The functions of the effects area (`0x2DC4D8`–`0x2F8000`) that [effects.md](effects.md) left skimmed (round of 2026-10-12): 102 functions, every one read as PLAN.md §4 asks (decompiled or disassembled, constants and gp words resolved, callers found with `code-calls`/`code-refs`). effects.md's prose stays the reference for what each effect draws; this doc adds the pieces around them. Most are the effect objects' constructors and destructors, the screen transition's small methods, the wipes it draws, and inline copies the compiler emitted that nothing calls.

## The light points (`GameModule+0x18`, the type-7 objects' manager)

The world's type-7 octree objects (render.md's draw lists) reach an effects manager at `GameModule+0x18` (vtable `0x487C50`, base `0x487C78`). Its `+0x14` (`0x2DBEB8`, slides area, read here only for the record it fills) projects each object's points into a list of screen-space quads: `+0x00` the count, then 0x30 bytes a quad from `+0x10`: `+0x00` the top-left corner (x, y, z, q), `+0x10` the bottom-right, `+0x20` the alpha (a distance fade × 128) and R, G, B × 128. `0x2DBCC0` sorts the list (`qsort` on the pairs at `0x5374C0`, comparator `0x2DBE90`), pushes a render state with texture 4 (`fog0` of `particle.ssh`, `gfx+0xF60`; re-read 2026-10-14: a copy of the top's, layer 7, the sorted bucket, depth key 0x3FF, clamped both ways, ALPHA_1 mode 5, ATST and Z writes as the bits `0x2DBD48`–`0x2DBE44` set, its kind the top's) and calls the manager's `+0x1C`, **`fx_points_draw`** (`0x2DC4D8`): GS packets of textured, alpha-blended sprites (PRIM 0x56; per quad ST, RGBAQ, XYZ2, ST, XYZ2), as many a packet as the packet buffer holds (((its size − 4) × 2) / 5 − 1); each quad in the sorted order: ST (0, 0) and (1, 1) times q (as floats), the colour R, G, B, A as truncated integers with Q = q, XYZ2 the corners' x and y as integers (already in the GS's 12.4 units) and Z = (int)(z × q). Each packet goes into the sorted bucket (when it holds fewer than 0xA28 records) under the state the manager pushed. Checked in the disassembly: ST and Q are float bits, only colours and positions are converted.

## The effect objects' constructors and destructors

The riders' effect objects (effects.md, *Where the effects run*) are classes with the Rider as a virtual base. Every one follows GCC 2's pattern: the constructor takes `(this, most_derived)`; with `most_derived` set it builds the Rider inside itself (`rider_construct` `0x11B698`) and keeps its pointer at `+0x00`; then it puts its vtables on the Rider (`+0x6E8`, `0x459790` at `+0x6D0`, its interface at `+0x6C0`), with copies adjusted by its offset on the stack when not most derived, and calls its reset. The deleting destructors put the vtables back the same way, free what the object allocated, then with flag bit 1 `rider_destruct` (`0x11B978`) and with bit 0 `mem_free`. In play the objects live inside the machine and are never deleted this way (backend-2.md, *The riding tail*).

| Object | Constructor (Rider at) | Reset | Destructor frees |
|---|---|---|---|
| wake `+0x3B0` | (read) | `fx_wake_reset` | `+0x0C` segments, `+0x10` vertices (`0x2DCAC8`) |
| spray `+0xB40` | (read) | (read) | the ten 0x210-byte dynamic emitters at `+0x28` (each through its vtable `+0x24`, then the array), `+0x2C` records, `+0x7C` the bone list (`0x2DEEF0`) |
| beam `+0xB00` | `fx_beam_init` `0x2E33A8` (`+0x40`) | `fx_beam_reset` | nothing (`0x2E34F8`) |
| boost ribbons `+0x610` | (read) | `0x2E6368` | `+0x3AC` the hands' ring; then `gfx_set_clear_alpha(0)` (`0x37C260`: `gfx+0x59F8` = 128 × (1 − 0)) (`0x2E61E8`) |
| track `+0x520` | (read) | `fx_trail_reset` | `+0x10` (the six strips are one block) (`0x2E8118`) |
| trick glow `+0x9C0` | `fx_trick_glow_init` `0x2EA808` (`+0x110`) | `fx_trick_glow_reset` `0x2EAAE8`: `+0x0C`, `+0x10` = 0 | nothing (`0x2EA988`) |
| air ribbon `+0xAD0` | (read) | (read) | `+0x04` the ring (`0x2EF258`) |
| fist glow `+0xC70` | `fx_punch_glow_init` `0x2F0BB0` (`+0xB0`) | `fx_punch_glow_reset` `0x2F0E70`: `+0xA0` = 0 | nothing (`0x2F0D10`) |
| button code `+0xD20` | `fx_cheat_init` `0x2F5F60` (`+0x10`) | `0x2F6218` (read) | nothing (`0x2F60B0`) |

`0x2DE090` (`fx_wake_clear_frame`, from `fx_wake_reset` with the wake + 0x60): the eased ground normal, carve side and board X (`+0x60`, `+0x70`, `+0x80`) set to the zero vector (`0x4FEB20`), the eased intensity and width (`+0x90`, `+0x94`) to 0. The trick glow's and fist glow's constructors run empty loops over three and four sub-objects (trivial constructors the compiler left as counted `nop` loops).

**Wrappers nobody calls.** `0x2F77E0`, `0x2F7808`, `0x2F7830`, `0x2F7858`, `0x2F7880`, `0x2F78A8`, `0x2F78D0` call the wake's, sparks', track's, anger's, beam's, air ribbon's and fist glow's resets with `this` unchanged; each is followed by an empty function. No code or data refers to any of them (`code-refs`, and no word in the ELF holds their addresses): they are out-of-line copies of inline methods, **not** this-adjusting thunks from the rider's vtables as effects.md says. `0x2F78D0`'s range also holds `+4` of `this`, and LensFX setters of `+0x6490` and `+0x6494` (the in-world-draw flag `lensfx_after_frame` tests). Likewise `0x2F7B98` (to `slides_free`, then getters of gp+0x9E0 and gp+0x9EC), `0x2F7BD0` (to the boost ribbons' reset `0x2E6368`) and `0x2F7BF8` (to `fx_trick_glow_reset`).

## The screen transition's methods (`transition_*`, the 0x84-byte object)

The object (`transition_new`, read): a managed object whose `+0x10` is a script object (`transition_obj_new` `0x2829F8`, [data-2.md](data-2.md)) with the interface vtable `0x487A70` at `+0x1C`; `+0x3C` a start clock, `+0x40` a pause count, `+0x44` running, `+0x48` the clock, `+0x4C`/`+0x50` the in and out wipes, `+0x54`–`+0x5C` in, hold and out (s), `+0x60` capture asked, `+0x64` capture pending, `+0x68`/`+0x6C` the captured texture's slot (−1 none), `+0x70` a progress pointer, `+0x74` the view, `+0x78` a tag word, `+0x7C` a captured texture to free, `+0x80` the frame it was asked at. `transition_start(in, hold, out | this, tag, in_wipe, out_wipe, capture, progress)` (floats in `$f12`–`$f14`): stops a running one first; with `capture` it asks the renderer for a 256 × 256 texture (`gfx` vtable `+0x1DC`) and, failing, deletes both wipes (their vtable `+0x0C` with 3) and returns 0.

- `transition_start_in` (`0x2E41F0`): in and hold as given, out 0, one wipe for the way in, no capture.
- `transition_start_out` (`0x2E4218`): running, only the out time and the out wipe change (returns 1); else a start with in and hold 0.
- `transition_start_capture` (`0x2E4268`): in and hold 0, the out time, the out wipe, capture on, `+0x70` the progress pointer (`transition_tick` then takes the clock as *progress × (in + hold + out)).
- `transition_stop` (`0x2E42A0`): when running, not running and not paused; both wipes deleted; the progress pointer cleared; with a captured texture, `+0x7C` = 1 and `+0x80` = the renderer's frame counter (`+0x394`), so `transition_tick` frees it three frames later; capture flags cleared; `+0x78` = 0.
- `transition_pause` (`0x2E4360`, `(this, on)`): not running, the count goes to 0; else up by one with `on`, down by one (not below 0) without. `transition_tick` holds the clock while it is non-zero.
- `transition_time_left` (`0x2E43A0`): running, max(0, in + hold + out − clock); else 0.
- `transition_script_start` (`0x2E48C0`, the script interface's `+0x20`): the script object's begin count up (`scriptobj_begin_count`); its data block (`+0x28` the wipe kind, `+0x2C` out, `+0x30` hold, `+0x34` in, `+0x38` the colour, `+0x3C` a start time): kind 7 (a white plain wipe) makes one wipe (`nis_wipe_make(engine, 7, colour)`) and starts a capture with out = `+0x34`, no progress pointer; any other kind makes two wipes of that kind and calls `transition_start(+0x34, +0x30, +0x2C, tag 2, …)`; the clock starts at `+0x3C`. So a script's transition with kind 7 fades out from a frozen frame. (The fields' in/out order is as the code reads them.)
- `transition_script_stop` (`0x2E4988`, `+0x28`): the end count down, `transition_stop`.
- `transition_destroy` (`0x2E3FF8`): both vtables, `transition_stop`, a pending captured texture freed now, the script object unregistered and destroyed, `managed_object_delete`.
- `transition_view` (`0x2F7D18`, the interface's `+0x48`): `+0x74`; the next function returns `+0x60`.
- `+0x78` is written by the starts (the tag: 2 from scripts) and cleared by the stop; nothing in the transition's code reads it.

## The wipes

A wipe is a 0x1C-byte object taken from four slots (`transition_slot_alloc`, base `0x2E4A98`, vtable `0x487A50`; its destructor `0x2F7D28` frees the slot `0x2E4A58` on bit 0): `+0x04` its colour (A, R, G, B, 0–1), `+0x14`, `+0x18` two words. `transition_draw` calls `wipe_window` (`0x2EB618`) first: the renderer's screen window (`gfx` vtable `+0x154`) into gp+0xA64 (its top) and gp+0xA68 (top + height) and gp+0xA6C (the height); with gp+0xA58 = 0 and gp+0xA60 = 1 these are the texture coordinates of the picture between the letterbox's bars, for a captured screen. **`wipe_quad`** (`0x2EB660`, `(z, rect, uv, colour)`): a four-vertex strip through `gfx_draw_strip` (vtable `+0x23C`): the corners (x, y), (x + w, y), (x, y + h), (x + w, y + h) with (u, v) likewise, the colour's R, G, B × 255 when the current state has no texture (`+0x10` = −1), × 128 when it has, alpha × 128, Q 1.

| Kind (`nis_wipe_make`) | Vtable | Made by | Draws (t the transition's 0–1) |
|---|---|---|---|
| 1, 7: plain | `0x487A30` | `0x2F7D88` (an inline copy, unreferenced; `nis_wipe_make`, `0x12F2D8` and `0x236008` build it inline) | `wipe_plain_draw` `0x2EB838`: the whole 640 × 480 screen, colour (A × t, R, G, B), uv (0, top, 1, height) |
| 2–5: slide | `0x487A10` | `wipe_slide_new` `0x2EB8D0(this, colour, dx, dy)`, dx, dy ints: (−1, 0), (1, 0), (0, −1), (0, 1) | `wipe_slide_draw` `0x2EB968`: the colour (alpha **not** × t) over the screen offset by (dx × (1 − t) × 640, −dy × (1 − t) × 480), clipped to the screen, its uv the matching part of the picture (× 1/640, 1/480, `gp−0x39AC`…`−0x39A0`): the cover slides in from a side as t goes to 1 |
| 6: iris | `0x4879F0` | `wipe_iris_new_random` `0x2EBB48(this, colour)`: the centre ((`rand_clock` % 1000, unsigned) × 0.64000005, (`rand_clock` % 1000) × 0.48000002), two draws; `wipe_iris_new` `0x2EBAB0(cx, cy, this, colour)`, unreferenced | `wipe_iris_draw` `0x2EBD88` (not a Ghidra function): r = (1 − t) × 800; the side quads left of cx − r and right of cx + r; 40 columns at angles kπ/39 (k = 0…39, step 0.08055366, the sine table `0x5049B8` at angle × 81.48733): x = clamp(cx + r cos, 0, 640), h = r sin; two 80-vertex strips (`gfx_draw_strip`) from the top down to clamp(cy − h, 0, 480) and from clamp(cy + h) to the bottom (`wipe_vertex` `0x2EBC70`, not a Ghidra function, makes each: ST from the screen point as the quads', colour as `wipe_quad`'s, place (x, y, 0, 1)). So everything outside a circle closing on the centre is covered. |

Destructors: `0x2F7D58` (plain), `0x2F7E00` (slide), `0x2F7E30` (iris): base vtable back, the slot freed on bit 0. The colour's alpha never multiplies by t in the slide and iris draws: those fade nothing, they move.

## `cCutSceneTransitionMan`'s small methods

State `+0x10`: 0 off, 1 at the target window, 2 easing back, 3 easing in; `+0x14` the progress, `+0x18` the duration, `+0x1C` a pause count, `+0x20` the window it started from, `+0x34` the target.
- `cutscene_trans_start_back` (`0x2EA4A8`, `(this, duration)`): state 1: progress 0, the duration; state 2: the progress rescaled to the new duration (progress / old × new); state 3: turned round, (1 − progress / old) × new; state 0: nothing; otherwise just state 2. Called by `nis_player_advance`.
- `cutscene_trans_off` (`0x2EA548`): when not off, state 0 and the renderer's window set back to `+0x20` at once (vtable `+0x14C`).
- `cutscene_trans_on` (`0x2EA588`): from off, the targets first (`cutscene_trans_targets`); state 1 and the window set to the target at once.
- `cutscene_trans_pause` (`0x2EA5E0`, `(this, on)`): **while easing (states 2, 3) the count is cleared**; at rest it goes up with `on`, down (not below 0) without. Called by `nis_player_pause`.
- `0x2F7EE0`: its destructor (`managed_object_delete`); after it a getter of `+0x10` and a setter of `+0x00` = 1.

## LensFX, the sun, the snowfall, the splashes

- `0x2E2588`: an empty constructor (returns `this`), the LensFX base's and the sun's sub-object's.
- `lensfx_base_destroy` (`0x2E2D88`): vtable `0x488020` at `+0x649C`; the renderer's after-frame callback removed (`gfx` vtable `+0x3AC` with (0, 0)); gp+0xA40 (the LensFX the sun draws from) = 0; freed on bit 0. `lensfx_construct` (`0x2EC140`: the base, then the vtable `0x487870`) and `lensfx_destroy` (`0x2EC178`, its vtable's `+0x0C`).
- `lensfx_after_frame_thunk` (`0x2E2E38`): the callback registered by `lensfx_base_construct`; calls `lensfx_after_frame` with its arguments.
- `sun_init` (`0x2F40A8`): the base, an empty loop over 16 flare elements, the visibility `+0x204` and the two flags `+0x2C`, `+0x2E` (halfwords) 0, then `sun_flares_init`.
- `snowbox_reset_gust` (`0x2E4C38`): the gust's time and length 0, the first-gust flag 1. `snowbox_delete` (`0x2E4C50`). `snowfall_destroy` (`0x2E5A40`): vtable `0x487948`, the twelve boxes (`+0x10`–`+0x3C`) deleted, between two calls of `0x3199F0` (a system routine run under the lock at `0x538500`; unread), `managed_object_delete`. `snowfall_reset` (`0x2E5FF0`, its vtable `+0x6C`): each box's `snowbox_reset_gust`. `0x2F7E90`: an empty method of the same vtable; after it an unreferenced 64-bit mask bit test.
- `splash_destroy` (`0x2F3340`): vtable `0x487BA0`, `managed_object_delete`.

## The rest

- `0x2EA1A8` (`fx_trail_draw_nop`, the track's own draw): unless gp+0x1440, and (with gp+0x1444) not for an AI rider (the interface's `+0x4C`), with more than one section it pushes and pops the render state and draws nothing: the tracks are drawn once for all riders by `fx_trails_draw`.
- The outfit emitters' object (`Rider+0x890`): `fx_outfit_emitters_new` (`0x2EC708`, from `rider_construct`: marked, `+0x04` the rider, `+0x08` 0, `+0x0C` the attached emitters' container, vtable `0x487858` at `+0xC4`) and `fx_outfit_emitters_new_fe` (`0x2EC790`, from `rider_view_load`: `+0x08` the front end's object instead, `+0x04` 0); both clear the fifteen slots with `0x2EC6F8` and `fx_outfit_emitters_clear` (`0x2EC818`). **Only each slot's first word (the container index) is set to −1**; the type and bone words are left as they were (effects.md has all three at −1). `fx_outfit_emitters_destroy` (`0x2EC850`): each slot holding an emitter has it removed from the container (`fx_attached_emitter_remove`) and set −1; freed on bit 0.
- `fx_views_free` (`0x2ECCC8`, the GameModule's leave): while gp+0xA7C (made) is set, each of the eight view records' nine WorldPainter queries deleted (vtable at `+0x04`, `+0x0C` with 3); gp+0xA7C = 0.
- `fx_view_lighting_debug_set` (`0x2EE020`): the debug name at gp+0x2540 as a light set (`irradiance_by_name_cached`). `fx_view_lighting_set3` (`0x2EE0B8`): the Lighting setting's fourth name (`0x2EEF18`) as a set.
- `vfx_view_settings_apply` (`0x2EFDC8`): read in effects.md; its row there is joined onto the previous row's line, so the coverage map missed it.
- The AI effects manager (`AIVisualEffectsMan`): `aivfx_base_init` (`0x2F0090`: `+0x00` 0, vtable `0x4876E8` at `+0x04`, gp+0xAA8 = `this`), `aivfx_man_destroy` (`0x2F0160`: the Avalanche object deleted, base vtable, freed on bit 0), `aivfx_man_tick` and `aivfx_man_draw` (`0x2F01D8`, `0x2F0208`: the object's vtable `+0x14` and `+0x1C`, which are `slides_update` and `slides_draw`). `0x2F8068`: the base's destructor.
- `vfx_man_destroy` (`0x2F0548`): vtable `0x487698` at `+0x44`; the seventeen toggles (`+0x00`–`+0x40`) deleted (vtable `+0x0C` with 3); the base vtable `0x487710`; freed on bit 0. `0x2F8038`: the base's destructor. The toggles' destructors (each the base vtable `0x487FF0` back, freed on bit 0): `0x2F7F18` LightGlow (`0x487828`), `0x2F7F48` DepthFog (`0x4877F8`), `0x2F7F78` HeightFog (`0x4877C8`), `0x2F7FA8` Shadow (`0x487798`), `0x2F7FD8` SnowSurface (`0x487768`), `0x2F7EB0` BoardTrail (`0x487918`), `0x2F8008` Flags (`0x487738`), `0x2F7C28` PowerUpFXToggles (`0x487CA0`), `0x2F7E60` SnowfallToggles (`0x4879C0`), `0x2F7CB8` SplashToggles (`0x487C20`) (vtables from `vfx_man_construct`'s allocations and their tags). `0x2F7918`: the toggle base's own deleting destructor (`0x487FF0`; also in `0x492B48`).
- The light points' manager's destructors: `0x2F7C58` (vtable `0x487C78`) and `0x2F7C88` (`0x487C50`), both setting `0x487C78` at `+0x04` and freeing on bit 0.
- `0x2F7960`: an unreferenced inline copy of the slides object's constructor (vtable `0x487FB8`, `slides_man_new`), not its reset (effects.md); then 32 unreferenced getters of the addresses gp+0x958 … gp+0x9D4 (the avalanche's debug tunables, `dbgmenu_avalanche`).
- The attached emitters (`Rider+0x88C`): `fx_attached_emitters_new` (`0x2F1578`: `+0x94`, `+0x9C` 0, `+0x98` the rider, vtable `0x487B40` at `+0xA4`, the container's set-up `0x2F1600`) and `fx_attached_emitters_new_fe` (`0x2F15B8`, from `rider_view_load`: `+0x9C` the front end's object, then the board flag cleared `0x2F1728`); `fx_attached_emitters_destroy` (`0x2F1668`, vtable `+0x0C`): the types' count gp+0xADC down, at 0 `fx_attached_types_free` (`0x2F1538`: the two type units' empty `0x2F8D20`, `0x2FA320`, then the table gp+0xAD8 freed and cleared); the ten slots (`+0x6C`–`+0x90`) deleted (their vtable at `+0x1F8`, `+0x24` with 3) and cleared; freed on bit 0. `fx_attached_emitter_destroy` (`0x2F14D0`): vtable `0x487B58` at `+0x1F8`, then the dynamic emitter's destructor (`0x370748`) with the flags. (effects.md's `0x2F1718` "the model, bones looked up again" only stores the model at `+0x94` and clears `+0x00`.)
- `0x2F6870`, `0x2F7790`: functions that return their first argument (a varargs stub; an empty constructor, the emitter block's, called by `fx_sparks_init`, `emitter_construct` and `dynemitter_construct`).
- `0x2F8098`, `0x2F80B8`: the effects unit's global constructor and destructor (from the tables at `0x43CAA0`, `0x43CB00`): `0x2F68B0` with (1, 0xFFFF) and (0, 0xFFFF).

## What other docs get wrong

- effects.md: `0x2F77E0`–`0x2F78D0` are not thunks from the rider's vtables (nothing refers to them); `0x2F7960` is a constructor, not the slides object's reset; `0x2F1718` doesn't look the bones up; the outfit slots' type and bone aren't set to −1; `0x2F50D8` is not "clear on unload" but the destructor's freeing of the eight boxes' near sets (only `rtl_free` `0x2F4F58` calls it), and `0x2F5E90` is listed twice (read as `rtl_light_geometry`, skimmed as "distance"); the row of `0x2EFDC8` is joined to the previous row; the wipe kinds are 1/7 plain, 2–5 slides and 6 an iris (not "directional wipes" with a sixth unknown).
- scripts.md: `0x2F8D68` and `0x2FA368` don't fill the natives' default blocks (each native fills its own on first call); they fill `0x4FA690`–`0x4FAA0C` and `0x4FAA10`–`0x4FAD8C`, which nothing reads ([scripts-2.md](scripts-2.md)).

## For the port

- The light points (`fx_points_draw`; `glowman_add` and `glowman_draw` in [ui-2.md](ui-2.md), *The glow manager*): ported 2026-10-12 (`ssx3_fx::points`, `ssx3-game`'s `fx/points.rs`): the type-7 objects (the particle instances, `ssx3_formats::world::particle`) filed by the view's walk and draw test with the occluders, laid out, sorted the farthest first and drawn as `fog0` sprites on layer 7 before the flag-8 models.
- The transition: the wipes are made as the game's (`ssx3_ride::nis::Wipe`, the iris's two `rand_clock` draws included, 2026-10-12) and `transition_pause`'s count is kept (`Fade::pauses`); `ssx3-game`'s `ride.rs` draws the plain and slide wipes, and `fx/wipe.rs` the iris (its 40 columns as `wipe_iris_draw` makes them, read in the disassembly 2026-10-12: the angle summed by 0.08055366, the sine table's index (int)(angle × 81.48733) & 0x1FF, x held to 0–640 by `min.s` only when not below 0); the capture (kind 7's frozen frame) and `transition_start_capture`'s progress pointer aren't ported, and nothing on the disc reaches them: every script header's start and end transition (149 and 164 of the 227 scripts) is kind 1, the director's cuts kind 1 or 8, the movie records kind 1 (scanned 2026-10-12). For the record, `transition_tick` (`0x2E43F0`) frees a stopped capture's texture three renderer frames on (`gfx` `+0x1E4`), and `transition_draw` (`0x2E4510`) asks for the capture (`gfx` `+0x1EC`) once the clock reaches in + hold, drawing nothing that frame, then draws the plain wipe with the captured texture under ALPHA_1 mode 5, its alpha 1 − t / out ([deviations](../deviations.md), *The cinematics*).
- `cCutSceneTransitionMan`: ported (2026-10-12, `ssx3_ride::nis::Letterbox`): its four states, the turn-round and rescale of the progress, and the pause rule; a presenting player's pause pauses it and the view's transition (`Fade::pauses`).
- Nothing else here changes what the port draws: the rest are constructors, destructors and code nothing calls.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2DC4D8` | `fx_points_draw` | read | The type-7 manager's quads as GS sprite packets (above). |
| `0x2DCAC8` | `fx_wake_destroy` | read | Frees `+0x0C`, `+0x10`; the virtual base's pattern. |
| `0x2DE090` | `fx_wake_clear_frame` | read | `+0x60`–`+0x80` zero vectors, `+0x90`, `+0x94` 0. |
| `0x2DEEF0` | `fx_spray_destroy` | read | The ten emitters, the records, the bone list. |
| `0x2E2588` | — | read | Returns `this` (empty constructor). |
| `0x2E2D88` | `lensfx_base_destroy` | read | Callback off, gp+0xA40 = 0, freed on bit 0. |
| `0x2E2E38` | `lensfx_after_frame_thunk` | read | The renderer's callback: `lensfx_after_frame`. |
| `0x2E33A8` | `fx_beam_init` | read | Constructor (Rider at `+0x40`), reset. |
| `0x2E34F8` | `fx_beam_destroy` | read | Vtables back; nothing to free. |
| `0x2E3FF8` | `transition_destroy` | read | Stop, captured texture freed, script object gone, deleted. |
| `0x2E41F0` | `transition_start_in` | read | In and hold, out 0, the in wipe. |
| `0x2E4218` | `transition_start_out` | read | Running: the out time and wipe; else a start. |
| `0x2E4268` | `transition_start_capture` | read | Out only, capture, a progress pointer. |
| `0x2E42A0` | `transition_stop` | read | Wipes deleted, the capture freed three frames later. |
| `0x2E4360` | `transition_pause` | read | The pause count up or down. |
| `0x2E43A0` | `transition_time_left` | read | max(0, in + hold + out − clock). |
| `0x2E48C0` | `transition_script_start` | read | The script interface's start from its data block. |
| `0x2E4988` | `transition_script_stop` | read | End count down, stop. |
| `0x2E4C38` | `snowbox_reset_gust` | read | Gust time and length 0, first gust 1. |
| `0x2E4C50` | `snowbox_delete` | read | Freed on bit 0. |
| `0x2E5A40` | `snowfall_destroy` | read | Twelve boxes deleted; `managed_object_delete`. |
| `0x2E5FF0` | `snowfall_reset` | read | Each box's gust reset. |
| `0x2E61E8` | `fx_boost_streamer_destroy` | read | Frees the hands' ring; `gfx_set_clear_alpha(0)`. |
| `0x2E8118` | `fx_trail_destroy` | read | Frees `+0x10`. |
| `0x2EA1A8` | `fx_trail_draw_nop` | read | Pushes and pops a state; draws nothing. |
| `0x2EA4A8` | `cutscene_trans_start_back` | read | Eases back, rescaling or turning the progress round. |
| `0x2EA548` | `cutscene_trans_off` | read | Off, the start window at once. |
| `0x2EA588` | `cutscene_trans_on` | read | On, the target window at once. |
| `0x2EA5E0` | `cutscene_trans_pause` | read | The pause count, cleared while easing. |
| `0x2EA808` | `fx_trick_glow_init` | read | Constructor (Rider at `+0x110`), reset. |
| `0x2EA988` | `fx_trick_glow_destroy` | read | Vtables back. |
| `0x2EAAE8` | `fx_trick_glow_reset` | read | `+0x0C`, `+0x10` = 0. |
| `0x2EB618` | `wipe_window` | read | The letterbox window into gp+0xA64, gp+0xA68, gp+0xA6C. |
| `0x2EB660` | `wipe_quad` | read | A coloured, textured screen quad. |
| `0x2EB838` | `wipe_plain_draw` | read | Full screen, alpha × t. |
| `0x2EB8D0` | `wipe_slide_new` | read | Colour, dx, dy. |
| `0x2EB968` | `wipe_slide_draw` | read | The cover slid in by (1 − t). |
| `0x2EBAB0` | `wipe_iris_new` | read | Colour and a given centre; unreferenced. |
| `0x2EBB48` | `wipe_iris_new_random` | read | Colour, a random centre (two `rand_clock`). |
| `0x2EBC70` | `wipe_vertex` | read | One strip vertex (not a Ghidra function). |
| `0x2EBD88` | `wipe_iris_draw` | read | Everything outside a shrinking circle (not a Ghidra function). |
| `0x2EC140` | `lensfx_construct` | read | Base, vtable `0x487870`. |
| `0x2EC178` | `lensfx_destroy` | read | Vtable, base destructor. |
| `0x2EC6F8` | — | read | A slot's first word −1. |
| `0x2EC708` | `fx_outfit_emitters_new` | read | The rider's form. |
| `0x2EC790` | `fx_outfit_emitters_new_fe` | read | The front end's form. |
| `0x2EC818` | `fx_outfit_emitters_clear` | read | The slots' first words −1. |
| `0x2EC850` | `fx_outfit_emitters_destroy` | read | Each held emitter removed; freed on bit 0. |
| `0x2ECCC8` | `fx_views_free` | read | The 72 queries deleted. |
| `0x2EE020` | `fx_view_lighting_debug_set` | read | gp+0x2540's name as a set. |
| `0x2EE0B8` | `fx_view_lighting_set3` | read | The fourth name as a set. |
| `0x2EF258` | `fx_air_streamer_destroy` | read | Frees `+0x04`. |
| `0x2EFDC8` | `vfx_view_settings_apply` | read | In effects.md (its row joined to another). |
| `0x2F0090` | `aivfx_base_init` | read | Object 0, vtable, gp+0xAA8. |
| `0x2F0160` | `aivfx_man_destroy` | read | The Avalanche object deleted. |
| `0x2F01D8`, `0x2F0208` | `aivfx_man_tick`, `aivfx_man_draw` | read | The object's `+0x14`, `+0x1C`. |
| `0x2F0548` | `vfx_man_destroy` | read | The seventeen toggles deleted. |
| `0x2F0BB0` | `fx_punch_glow_init` | read | Constructor (Rider at `+0xB0`), reset. |
| `0x2F0D10` | `fx_punch_glow_destroy` | read | Vtables back. |
| `0x2F0E70` | `fx_punch_glow_reset` | read | `+0xA0` = 0. |
| `0x2F14D0` | `fx_attached_emitter_destroy` | read | Vtable, the dynamic emitter's destructor. |
| `0x2F1538` | `fx_attached_types_free` | read | The type table freed. |
| `0x2F1578` | `fx_attached_emitters_new` | read | The rider's form. |
| `0x2F15B8` | `fx_attached_emitters_new_fe` | read | The front end's form. |
| `0x2F1668` | `fx_attached_emitters_destroy` | read | The types' count, the ten slots. |
| `0x2F3340` | `splash_destroy` | read | `managed_object_delete`. |
| `0x2F40A8` | `sun_init` | read | Visibility and flags 0; the flares. |
| `0x2F4F58` | `rtl_free` | read | The lighting query deleted, the boxes freed, freed on bit 0 (from `gamemodule_leave`). |
| `0x2F50D8` | `rtl_boxes_free` | read | The eight boxes' near-set lists freed. |
| `0x2F5F60` | `fx_cheat_init` | read | Constructor (Rider at `+0x10`), the state cleared. |
| `0x2F60B0` | `fx_cheat_destroy` | read | Vtables back. |
| `0x2F6870` | — | read | Returns its first argument (varargs stub). |
| `0x2F7790` | — | read | Returns `this` (the emitter block's empty constructor). |
| `0x2F77E0`, `0x2F7808`, `0x2F7830`, `0x2F7858`, `0x2F7880`, `0x2F78A8`, `0x2F78D0` | — | read | Unreferenced wrappers of seven resets (above). |
| `0x2F7918` | — | read | The toggle base's deleting destructor. |
| `0x2F7960` | — | read | Unreferenced: the slides object's constructor; 32 tunable getters. |
| `0x2F7B98`, `0x2F7BD0`, `0x2F7BF8` | — | read | Unreferenced wrappers (`slides_free`, the boost reset, the glow reset) and getters. |
| `0x2F7C28`, `0x2F7CB8`, `0x2F7E60`, `0x2F7EB0`, `0x2F7F18`, `0x2F7F48`, `0x2F7F78`, `0x2F7FA8`, `0x2F7FD8`, `0x2F8008` | — | read | The toggles' destructors (above). |
| `0x2F7C58`, `0x2F7C88` | — | read | The light points' manager's destructors. |
| `0x2F7D18` | `transition_view` | read | `+0x74`. |
| `0x2F7D28` | `wipe_destroy` | read | The base's: the slot freed. |
| `0x2F7D58`, `0x2F7E00`, `0x2F7E30` | — | read | The plain, slide and iris wipes' destructors. |
| `0x2F7D88` | `wipe_plain_new` | read | Unreferenced copy of the plain wipe's constructor. |
| `0x2F7E90` | — | read | Empty snowfall method; a mask bit test after it. |
| `0x2F7EE0` | `cutscene_trans_destroy` | read | `managed_object_delete`. |
| `0x2F8038`, `0x2F8068` | — | read | The VisualEffectsMan and AI managers' base destructors. |
| `0x2F8098`, `0x2F80B8` | — | read | The unit's global constructor and destructor (`0x2F68B0`). |
