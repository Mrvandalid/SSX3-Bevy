# Script objects, second half (`0x357F30`–`0x3618F8`)

The functions of the script-object area that the second pass of [scripts.md](scripts.md) skimmed, read in full (2026-10-12), continuing [script-objects-1.md](script-objects-1.md). The classes, their natives and what the riders meet are in [scripts.md](scripts.md) (*The object classes*, *Modifiers*); this doc adds what the skimmed functions do, class by class. Field offsets are from the start of the class's own allocation unless said otherwise. A vtable's entries are 8 bytes (an adjustment halfword, then the function) from `+0x08`, so the methods sit at `+0x0C` + 8k; "`+0x14`" below is the slot.

`0x2D1900` is the world (its location table), `0x2D1908` the world's collision grid (eight roots of 0x14 bytes chosen by the signs of an `octree_key`; `+0xA0` a change count each removal raises), `0x2D1A08` the instance pool (`InstancesMan`). The stream's vtable is as in script-objects-1. `0x4FEB20` is the zero vector, `0x4FEBA0` the identity (set by the camera's static initialiser). `0x3618F8` itself starts the render area (it registers two handlers through `0x361A60`) and is left to it.

## The modifier root (vtable `0x490D28`)

The base of every modifier and of the BoostModifier: `+0x00` a word (the BoostModifier's alive flag), `+0x04` the vtable. Its slots: `+0x0C` destroy (`modroot_destroy` `0x3606F0`: its vtable back, freed with bit 0), `+0x14`, `+0x1C` stubs (`0x360720`, `0x360728`), `+0x24` the word (`0x360730`, alive), `+0x2C` 0 (`0x360738`), `+0x34` save the word (`modifier_save_word` `0x357F80`). `modroot_load` (`0x357F30`, no caller) reads the word back with this vtable; `0x3606D0` (inside `0x3606C8`, no caller) constructs one with the word 1.

## RailMan (type 18, vtable `0x48E750`)

The list of spline rails turned off (native 35, [scripts.md](scripts.md) *Spline rails*), one per game at `[gp+0xF68]` (`0x4A39D8`). Built on a managed member (`object_member_new` with type 0x12); `+0x18` 128 slots, each a spline id (index << 8 | location) or −1.

- `railman_new` (`0x357FB8`, from `spline_rails_set` when there is none yet): the member, the vtable, every slot −1 (the loop runs twice over the same 128 words).
- `railman_load` (`0x358050`, from `world_object_load`): the slots read back (0x200 bytes), then `spline_rails_off` for each slot that holds a spline, so the save state's rails go out of the grid again. `spline_rails_off`/`_on` take the slot index, not the id.
- `railman_destroy` (`0x358130`, `+0x0C`): each listed spline back on (`spline_rails_on`), the member's destructor (`object_member_destroy`), `[gp+0xF68]` cleared.
- `railman_unload_location` (`0x3581C8`, from `0x230350`, a section unloaded): every listed spline of that location back on, so its slot frees.
- `railman_save` (`0x3586F8`, `+0x64`): the member's save, the 0x200 bytes.
- Its location (`+0x5C`, `0x361840`) is −1: `objects` never drop it with a location.

## AnimCombo (type 3, vtable `0x48E598`; unused)

Native 5 (no call site) makes one: an AnimObject at `+0x18` (`0x341568` with type 3; its animated base A at `+0x34`, its object part at `+0x48`, its object vtable at `+0x54`, flags `+0x5A`) after 0x18 bytes of its own: `+0x00` a step a tick, `+0x04` its clock, `+0x08` a start, `+0x0C` an end, `+0x10` the AnimObject's time when it began, `+0x14` running, `+0x15` finished, `+0x16` finish at the end, `+0x17` keep the offset after; `+0x84` a matrix per animated object.

- `animcombo_new` (`0x358748`; record word k = parameter k): start = parameter 10 × 1/30 (`0x49FFEC`), or parameter 4 (the AnimObject's start, already in seconds) when negative; end = parameter 11 × 1/30, or the model's length (`+0x80` → `+0x14`) when negative; step = parameter 12 × 1/30 / the game manager's rate (60); `+0x16` = parameter 13 ≠ 0, `+0x17` its sign bit; the matrices allocated (`+0x74` × 0x40), the flags and clock 0.
- `animcombo_snapshot` (`0x358AF8`): each animated model object's animator matrix (`+0x90` of its 0xD0-byte record) copied into `+0x84`.
- **Set property** (`animcombo_set_property` `0x358A98`, `+0x124`): key 130 (0x82), when neither running nor finished: `+0x10` = the AnimObject's time, the snapshot, running, the clock to the start. Other keys go to the AnimObject's (`0x341AB0`).
- **Step** (`animcombo_step` `0x358980`, `+0x7C`): the AnimObject's two step times (`+0x3C`, `+0x40`) to 10¹⁰ (`gp−0x2A78`); finished: nothing; not running: the AnimObject's tick (`0x341810`). Running: the AnimObject's delay (`+0x24`) holds below 0 and counts down above it (the object marked moved either way); at 0 the step times become A's `+0x00`, the clock gains the step and, at or past the end, stops there, sets finished when `+0x16` says so and stops running; then event 5 (`anim_raise_event5`), returning 0 if the instance's object is no longer this one; else marked moved.
- **Sample** (`animcombo_sample` `0x358C08`, `+0x1A4`): `anim_sample_all` on A; then, while running, or after it with `+0x17` set and finished, each animated object's animator premultiplied by its snapshot (`animator_premultiply`): the clip plays relative to the pose it started from. Nothing feeds the clock into the pose: while running the AnimObject's own tick doesn't run, so its time stands; the clock only decides the end.
- **A rail's motion** (`animcombo_rail_motion` `0x358A58`, `+0x154`): the wrapper's, then the hit's `+0x20` and `+0x30` overwritten with zero: an AnimCombo gives a rail no motion.
- `animcombo_wrapped_end` (`0x358B90`, `+0x11C`): `object_wrapped_end` unless finished. `animcombo_destroy` (`0x358918`: its vtable, the matrices freed, the AnimObject's destructor, freed with bit 0), `animcombo_load` (`0x358878`: the AnimObject's load, its 0x18 bytes, the matrices allocated and snapshotted again), `animcombo_save` (`0x358BB8`). `+0x9C` returns itself (`0x361850`); `+0xFC` the direction (`0x361858`: running, the sign of the step; else of the AnimObject's rate `+0x28`; 1 for ≥ 0, −1 below).

## AnimDelta (type 2, vtable `0x48E3E0` at `+0x3C`; unused)

Native 4 (no call site): an AnimObject (`0x341568` with type 2) with a budget of playing time at `+0x6C` (0), `+0x04` (running) 0.

- **Step** (`animdelta_step` `0x358D98`, `+0x7C`): the step times to 10¹⁰ (`gp−0x2A74`); done (`+0x08`): nothing. With a budget left (> 0): a delay below 0 marks the object moved and stops; at 0 the budget loses |rate| (`+0x10`), clamped at 0; then the AnimObject's tick, and running = budget > 0. Without a budget: a delay above 0 counts down, the object marked moved. (The end call after it, under done, can't run: done was 0 on entry.)
- **Set property** (`animdelta_set_property` `0x358E98`): key 140 (0x8C) adds value × 1/30 (`gp−0x2A70`) to the budget; others the AnimObject's. So a script would play it a number of frames at a time.
- `animdelta_new` (`0x358CF0`), `animdelta_load` (`0x358D38`: the AnimObject's load, the budget), `animdelta_save` (`0x358ED8`), destroy (`0x3618A8`: its vtable, the AnimObject's destructor with the same flags); `+0x9C` itself (`0x3618D0`). Its `+0x154` and `+0x1A4` are the AnimObject's.

## SplineModifier (vtable `0x48EBC0`)

`splinemod_new` (`0x358F28`, from `object_add_spline`, native 19's record): `+0x00` the vtable; `+0x30` the end mode (parameter 2); `+0x34` the facing (3); `+0x38` the turn, parameter 5 × 0.017453294 (`gp−0x2A6C`, `0x3C8EFA36`); `+0x40` the acceleration, parameter 9 × 100; `+0x44` its time (parameter 10); `+0x4C` the half-size 0; `+0xD8` the spline reference (`splineref` from parameter 1, `0x344C88`; `+0xE4` its length); the speed (`splinemod_set_speed` `0x359150`: parameter 4 × 27.777779, `gp−0x2A68`, into `+0x48`); the position `+0x3C`: 0, or the length for a negative parameter 4, or parameter 6 when not 0; then **`rand_range(−1, 1)` × parameter 7** added (one `rand` draw per SplineModifier made, even with parameter 7 at 0), and 0 if outside [0, length]; `+0x50` stopped 0, `+0x54` moving = parameter 8 ≠ 0, `+0x58` moved 1, `+0xB0`/`+0xC0` zero, `+0xD0`/`+0xD4` 0.

- **Done** (`0x361610`, `+0x34`): its stop `+0x50`, set at an end in end modes 0 and 4; `0x361618` (`+0x3C`) clears it. `wrapper_tick` asks it after the second pass and, when set, clears it and ends the object (`+0x114` with 1: event 4, else the object destroyed with its modifiers). The MultiSplineModifier's and the Magnet's `+0x34` are `0x360618`, 0: they never end their object. Ported 2026-10-13.
- **Set property** (`splinemod_set_property` `0x359980`, `+0x2C`): key 400 a new speed (value in km/h, as above), 401 go, 402 the speed turned round; each sets moving and clears stopped.
- `splinemod_load` (`0x3590A0`, from `modifier_block_read`: 0x50 bytes at `+0x10`, the reference, the vectors zero, moved; no draw) and `splinemod_save` (`0x3599F8`, `+0xDC`).
- Its other slots: destroy `0x3615E0` (the base vtable, freed with bit 0; the reference isn't released), `+0x34` stopped (`0x361610`), `+0x3C` clears stopped (`0x361618`), `+0x64`/`+0x6C` the moving bounds at `+0x10` (`0x361620`, `0x361628`), `+0x74`/`+0x7C` the half-size `+0x4C` (`0x361640`, `0x361648`), `+0x8C` moved (`0x361650`), `+0x94` the matrix `+0x60`, placed first when moved (`0x361658`), `+0xD4` kind 1 (`0x3616A0`).

## MultiSplineModifier (vtable `0x48EAD8`)

Fields as the constructor (`0x359A50`, read) sets them: `+0x04` the copy count, `+0x14` the speed, `+0x18` the copies' radius, `+0x30` dirty, `+0x34` a hold count, `+0x38` a matrix per model object, `+0x3C` the copy records (0x60 each), `+0x40` the instance, `+0x44` the copies' instances, `+0x48` the spline reference.

- `multispline_alloc` (`0x359DF0`): the three arrays (model objects × 0x40, copies × 0x60, copies × 4).
- `multispline_take_copies` (`0x359EB8`, from the constructor): one pool instance a copy (`instman_take`). `multispline_copy` (`0x359F20`, read 2026-10-20): the instance's first 0xA0 bytes copied over copy 0 (its id `+0x78` kept), and over each copy k ≥ 1 by `instman_copy` (`0x350D38`: the same, flag 0x2000 set), each of those then flags `+0x08` & ~0x40 | 0x20, & ~0x100. So a copy carries its instance's stream bytes (`+0x7C`–`+0x7F`: its location and leaf page) and passes the draw test's streaming half as the instance does (ported: `ssx3-game`'s `world::ScriptCopy::stream`, `world/stream.rs` `show_copies`).
- `multispline_load` (`0x359BE0`, from `modifier_block_read`): 0x34 bytes at `+0x04`, the reference, the instance, the arrays, each copy's pool index read and claimed (`instman_claim`), `multispline_copy`, the placing (`0x35A0C0`), dirty. `multispline_save` (`0x35B070`): the 0x34 bytes, the reference, the instance, each copy instance's `+0x78`.
- `multispline_destroy` (`0x359D18`): the copies out of the grid (`multispline_copies_unlink` `0x35A248`: each copy k ≥ 1's box `+0x30` keyed and removed from the grid, a node left empty (its eleven words zero) freed), the arrays freed, each copy back to the pool, the base vtable, freed with bit 0.
- `multispline_set_speed` (`0x35A018`: value × 27.777779, `gp−0x2A30`), `+0x1C` the placing (`0x35A0A0` → `0x35A6E8`), `multispline_hold`/`_release` (`0x35A598`/`0x35A5A8`: `+0x34` up and down, from the wrapper's).
- `multispline_instance_matrix` (`0x35A5B8`, `+0x9C`, an instance): placed first when dirty; for its own instance the object's `+0xC4`, for a copy the copy's matrix `+0x10`. `multispline_instance_matrices` (`0x35A628`, `+0xBC`): for its own instance the object's rest matrices (`+0xD4`/`+0xDC`, 0 without); for a copy the object's `+0x10C` built about the copy's matrix into `+0x38`.
- `multispline_update_pose` (`0x35A6B8`, `+0x24`): the object's `+0x19C`.
- Slots: `+0x64` (`0x3616A8`, read) and `+0x6C` (`0x3616B8`: copy 0's bounds), `+0x74`/`+0x7C` the radius (`0x3616D8`, `0x3616E0`), `+0x94` copy 0's instance's matrix, placed first when dirty (`0x3616E8`), `+0xD4` kind 2 (`0x361738`).

## RailModifier (vtable `0x490B40` at `+0x08`)

Native 48 (`railmod_new`, read) on an object; the ModifierBlock's list at `+0x1C`. Fields: `+0x00`/`+0x04` the list link, `+0x10`/`+0x20` its box in the grid, `+0x30` the spline, `+0x34` the model object (−1 none), `+0x40` the instance, `+0x44` its grid item (0x10 bytes: `+0x08` kind 2, `+0x0C` this), `+0x50` the inverse of the rail's rest matrix.

- `railmod_rest_inverse` (`0x35BBB0`): the rest matrix: for −1 the instance's matrix (`+0x10`); else model object k's local matrix (translation × the instance's scale `+0x84`), times each parent's (scaled the same), times the instance's matrix. Then inverted as a rigid one (the 3×3 transposed, the translation −T through it). The grid item is allocated.
- `railmod_motion_matrix` (`0x35C068`): the inverse × model object k's matrix now (`instance_object_matrix`): what carries the spline's points from where they lay to where they are.
- `railmod_bounds` (`0x35BB08`): the object's moving bounds (`+0x164`/`+0x16C`) when it has them, widened by 100 cm each way. `railmod_update` (`0x35BFA8`, `+0x1C`, each second pass): the bounds, and the item moved in the grid from the old box to the new (`octree_move` `0x328CA8`, kind 2). `+0x24` is a stub (`0x35CAA8`).
- `railmod_load` (`0x35B550`): the 0x30 bytes, the instance, the inverse, the item into the grid by its box, and each of the spline's own segments (box `+0x6C`–`+0x80`) taken out of the grid, as `railmod_new` does. `railmod_save` (`0x35C008`: the 0x30 bytes, the instance). `railmod_destroy` (`0x35B838`): the item out of the grid and freed, every segment back (kind 2, `octree_insert`), the list base's vtable (`0x490B70`), unlinked (`raillist_remove`), freed with bit 0.
- The list helpers (copies of `link_push_front`, `link_push_back` and `link_remove`): `raillist_push_front` (`0x35B138`), `raillist_push_back` (`0x35B158`), `raillist_remove` (`0x35B198`). The list base's destroy (`0x360808`: its vtable, unlinked, freed) and its `+0x14` stub (`0x360858`).

**`railmod_nearest`** (`0x35C160`; 19 callers, the rail queries; `(railmod, …, point q, mask, found, best, hit)`): nothing unless the spline's flags (`+0x1C`) meet the mask. Then with the motion matrix, for each segment of the spline (`+0x24`, next at `+0x64`, `+0x20` of them): its cubic M = the segment's coefficient rows (`+0x10`–`+0x40`, for t³, t², t, 1) through the motion. P(0) = the last row; d₀ = |q − P(0)|. A pass over the chords at t = ¼, ½, ¾, 1: u = (q − P₋)·(P − P₋)/|P − P₋|², 0 below 0 and 1 from 1; d = |q − (P₋ + u (P − P₋))|; the chord ending at i/4 kept when strictly nearer (ties keep the earlier; index 0 is P(0)). The bracket by that index from two tables (`0x48E148`: 0, 0, 0, ¼, ¼; `0x48E160`: ¾, ¾, 1, 1, 1). Then a golden-section search (0.381966, `0x4A005C`; 0.618034, `0x4A0060`) of at most 24 steps, until the bracket is 0.0005 wide (`0x4A0064`): with x₁ = a + 0.381966 (b − a) and x₂ = a + 0.618034 (b − a), when d(x₂) < d(x₁) a moves to x₁ and the new point is 0.618034 x₂ + 0.381966 b, else b moves to x₂ and the new point is 0.618034 x₁ + 0.381966 a. **The answer is the last point evaluated**, not the nearest of the bracket. When nothing was found yet or it is nearer than the best: found, best = d, and the hit gets the point, the tangent (3t², 2t, 1, 0)·M normalised (`+0x10`), zero motion (`+0x20`, `+0x30`), kind 2 (`+0x44`), the surface (the spline's `+0x28`, `+0x4C`), the instance (`+0x50`), `+0x54` 0, the spline (`+0x58`), the model object (`+0x5C`), `+0x60`/`+0x64` −1, t (`+0x68`), `+0x6C`/`+0x70` 0.

## RollerModifier's load and save (vtable `0x48E9F0`)

- `rollermod_load` (`0x35DA38`, from `modifier_block_read`): the body (`body_new` `0x35CAB0`, which returns itself; `body_load` `0x35D500`, 0x50 bytes at `+0x30`), the collision object (`0x32BFD0` at `+0xE0`) copied from the instance's entry (`0x3A6828`, `0x3A6838` → `0x327790`), 0x28 bytes at `+0x04`, the instance `+0xD0`; then as `rollermod_new`: the centre of mass `+0x2B0` from the sphere tree's root (`+0x178` → `+0x2C`), its box halved into `+0x280`, the matrix (`rollermod_matrix`) turned from the quaternion into `+0x240`–`+0x270`, the collision object's scale 1 (`0x32C110`), `rollermod_inertia`, `body_derive`.
- `rollermod_save` (`0x35DCA8`, `+0xDC`: `body_save` `0x35D4C8`, the 0x28 bytes, the instance); `+0x1C` a stub (`0x35E850`).
- Slots: destroy `0x361740`, `+0x34` done (`0x361778`: the clock `+0x20` ≥ 17 s), `+0x44` 0 (`0x361770`), `+0x4C` 0 (`0x3617C0`, read), `+0x54` kicked again with the clock back to 0 (`0x3617A0` → `rollermod_kick`), `+0x64`/`+0x6C` the bounds `+0x220` (`0x3617E0`, `0x3617C8`), `+0x74`/`+0x7C` the half-size `+0x24` (`0x3617E8`, `0x3617F0`), `+0x94`, `+0x9C` the matrix `+0x240` (`0x3617F8`, `0x361800`), `+0xD4` kind 5 (`0x361808`).

## The other motion modifiers' slots

- **Position** (`0x48EF60`): destroy `0x361390`, `+0x14` stub `0x3613C0`, `+0x8C` dirty `+0x44` (`0x3613C8`), `+0xD4` kind 3 (`0x3613D0`), `+0x64`/`+0x6C` bounds `+0x10` (`0x3613D8`, `0x3613E0`), `+0x74`/`+0x7C` half-size `+0x40` (`0x3613F8`, `0x361400`), `+0x94` the matrix `+0x50`, placed first when dirty (`0x361408`).
- **Parent** (`0x48EE78`, on the Position's): destroy `0x361450`, `+0x14` dirty set (`0x361480`), `+0x84` `+0x90` (`0x361490`), `+0xD4` kind 4 (`0x361498`).
- **Magnet** (`0x48ED90`): destroy `0x3614A8`, `+0x8C` `+0x50` ≠ 0 (`0x3614D8`), `+0xA4` takes the instance query (1, `0x3614E8`), `+0x64`/`+0x6C` bounds `+0x20` (`0x3614F0`, `0x3614F8`), `+0x74` `+0x40` (`0x361510`), `+0x7C` stub (`0x361518`), `+0xD4` kind 6 (`0x361520`), `+0x94` the matrix `+0x60`, placed when `+0x50` (`0x361528`).
- **Slide follower** (`0x48ECA8`): destroy `0x361570`, bounds `+0x10` (`0x3615A0`, `0x3615A8`), half-size `+0x30` (`0x3615C0`, `0x3615C8`), kind 7 (`0x3615D0`), `+0x94` the matrix `+0x40` (`0x3615D8`).
- **The modifier base** (`0x490D68`): destroy `0x3605C8`; every other slot a stub: `+0x34` 0, `+0x44` and `+0x4C` 1 (`0x360628`, `0x360630`), `+0x64` 0, `+0x74` 0.0, `+0x84`–`+0xAC` 0, `+0xCC` and `+0xD4` 0, `+0xDC` nothing (`0x3606C8`); the rest `jr ra`.

## TexFlip (unused by the scripts)

A texture flip-book (native 22, no call site; read back by `modifier_block_read`). `texflip_new` (`0x35EB80`, from `object_add_texflip`; record word k = parameter k): `+0x00` the mode (1), `+0x08` the rate a tick (parameter 4 / 60) and `+0x0C` the same kept, `+0x10` backwards (3), `+0x14` the frame (2; negative: ⌈8 r⌉ with r from `rand_clock`, not the game's `rand`), `+0x18` the instance, `+0x04` the phase 0. `texflip_build` (`0x35ECE0`): `+0x1C` the model's material count (`+0x94` table), `+0x20` the frame count of the first material with frames (`+0x10`), the current frame applied, and a draw table at `+0x24` (0xC4 bytes zeroed: the count, then per material the model's own or a 0x14-byte copy at `+0x48` + 0x14 k with the texture of the current frame and the material's `+0x0C`). Its words 1–3 are set to −1 at `+0x4A` for every animated material, so only the first copy gets them; the others keep 0 (a slip in the game).

- `texflip_set_frame` (`0x35EE40`): the frame, held below the count (no lower bound); `texflip_apply` (`0x35EE70`): each animated material's copy takes that frame's texture.
- **Tick** (`texflip_tick` `0x35EED8`, from `modblock_tick`): with a rate above 0 the phase gains it; at 1 it drops by 1 and: mode 0 a frame forward (backward with `+0x10`), wrapping; mode 1 a frame forward and mode 2 at 10 frames a second; mode 2 a frame forward and mode 1 at the kept rate × (0.25 + 0.75 r), r from `rand_clock` (a blink). Then the frame applied.
- **Set property** (`texflip_set_property` `0x35F060`): key 300 the rate (raw), 301 the frame ⌈value⌉ for 0 ≤ value < 9, 302 the next frame, wrapping to 1, not 0.
- `texflip_load` (`0x35EC70`: 0x18 bytes, the instance, built again) and `texflip_save` (`0x35F150`).

## UV scroll: the rest

- `uvscroll_load` (`0x35F250`, 0x50 bytes) and `uvscroll_save` (`0x35F860`).
- **Set property** (`uvscroll_set_property` `0x35F5F8`): keys 200 and 201 the speed's v and u (`+0x3C`, `+0x38`) for values in [−1, 1]; 202 and 203 the run and the rest (`+0x08`, `+0x0C`) in [0, 60]; 204 and 205 the offset's u and v (`+0x30`, `+0x34`) in [−4, 4]; a value outside its range is ignored. (Layout from `uvscroll_new`: `+0x00` the mode, `+0x30`/`+0x34` the offset, `+0x38`/`+0x3C` the speed, `+0x08` run, `+0x0C` rest, `+0x14` the turn a tick, `+0x20` the axis.)

## The modifiers' static initialiser

`modifiers_static_init` (`0x35F8D8`, called with 1 and 0xFFFF by `0x3618D8`, a `.ctors` entry at `0x43CAC0`): writes fourteen 4×4 tables at `0x4FF140`–`0x4FF4BC` from constants (`gp−0x29D0`–`gp−0x28C0`, 0, 0.5, 1) and the Catmull-Rom basis at `0x4FF4C0` (rows (−0.5, 1, −0.5, 0), (1.5, −2.5, 0, 1), (−1.5, 2, 0.5, 0), (0.5, −0.5, 0, 0)) and part of one at `0x4FF500`; then clears the managed members' list head (`[gp+0x2918]`). Only the basis is read anywhere (the flex rails' segments and an uncalled copy of them after `0x361088`); nothing reads the other tables. `0x35F898` (no caller) is an empty variadic stub returning its first argument.

## The object base's stubs and small methods

The object base (`0x4915F0`) and its managed bases (`0x491870`, `0x4917F0`, `0x491770`):

- `+0x14` tick: `object_tick_step` (`0x3603B0`: the object's own `+0x7C`), so for DeadNode, Hide, RestoreNode, Flag and DeadFade the tick is their `+0x7C`; for the first three that is `0x3603D8`, returning 1, so they do nothing.
- `+0x34`, `+0x3C` (`0x3602C8`, `0x360308`): this object's serial (`+0x14`) ≤, and =, another's (its `+0x44`); `+0x44` the serial (`0x360348`). After `0x360348` lie unreferenced helpers of the serial counters `[gp+0x2B08]`, `[gp+0x2B0C]`.
- `+0x54` is-type (`0x360268`: the type `+0x10` equals the argument); after it, unreferenced: the type, set, test and clear the moved bit, and a lookup in the word table at `0x44ABF0`.
- `+0x5C` the location (`0x3603E8`, the instance's `+0x78` byte); the managed bases' and the SkyBox's `+0x5C` is −1 (`0x360230`).
- `+0x74` 1 (`0x360260`), `+0x7C` 1 (`0x3603D8`), `+0x84` takes modifiers 0 (`0x3603E0`; the wrappers' 1, `0x360898`), `+0x8C` 1 (`0x3603F8`), `+0xC4` and `+0xCC` the instance's matrix (`+0x10`, `0x360438`, `0x360448`), `+0xF4` 0.0 (`0x360478`); `+0x9C`–`+0xBC`, `+0xD4`–`+0xEC`, `+0xFC`, `+0x104`, `+0x134`, `+0x13C`, `+0x164`, `+0x16C`, `+0x174` 0; the rest (`+0x1C`, `+0x24`, `+0x2C`, `+0x4C`, `+0x6C`, `+0x94`, `+0x124`, `+0x12C`, `+0x144`, `+0x14C`, `+0x154`, `+0x15C`) nothing or 0.
- The wrappers: `+0x1C` second pass (`0x360868`: their `+0x194`, the moving bounds), `+0x17C` a stub (`0x360890`), `+0x19C` clears the moved bit (`0x3608A0`).
- Destructors: DeadNode `0x3604F0`, Hide `0x360538`, RestoreNode `0x360580` (each its vtable, `object_base_destroy`), Object `0x360B00` and Debounce `0x360F98` (`wrapper_destroy`), Particle `0x361818`, Conveyor `0x360FC8`, Counter `0x360FF8`. DeadNode's and Hide's `+0x114` (end), `+0x11C` and `+0x124`, Hide's `+0x144` (touch), RestoreNode's `+0x114`/`+0x124` and DeadFade's `+0x124` are stubs (so these objects never end through `object_end`), as are Boost's `+0x18C`/`+0x194`.
- **Debounce's touch** (`+0x144`, `0x360FC0`) is a stub: the Debounce itself ignores touches (the object it wraps is touched through its own scripts).

## The animated classes' small methods

With A the animated base (the slots adjusted to it): `+0x7C` the base's step returns 1 (`0x360B28`); `+0xF4` A's `+0x00` × 30 (`0x360B30`); `+0x1AC` the base's rate 0.0 (`0x360B48`); `+0xD4` has matrices (1, `0x360B58`); `+0xDC` the posed matrices (`0x360B60`, updated first when the object is marked moved, through `+0x19C`), `+0xEC` matrix k of them (`0x360BA8`). AnimObject: `+0x9C` itself (`0x360C18`), `+0xFC` the rate's sign (`0x360C38`: 1 for ≥ 0, −1), `+0x8C` done (`0x360C60`). AnimTeeter: destroy (`0x360EC8`: its vtable, `anim_base_destroy` on A at `+0x30`, freed with bit 0), `+0x9C` itself (`0x360F20`), `+0xFC` the sign of its last step (`0x360F28`).

The animators' kinds (vtables `0x490460`, `0x490440`, `0x490420`): the destructors (`0x360CA0`, `0x360D58`, `0x360E08`: the base vtable at `+0x84`, freed with bit 0) and `animator_identity` (`0x360D88`: the identity into `+0x90`). The constructors `0x360C68`, `0x360D10`, `0x360DC8` and `0x360CD0` (the translation channels negated) have no caller (their inline copies are used); after `0x360E08` lie unreferenced getters.

## Other small methods

- **BoostModifier**: destroy `0x360F50`, `+0x2C` 1 (`0x360F80`), `+0x4C`, `+0x54` stubs (`0x360F88`, `0x360F90`).
- **Conveyor** `+0x9C` its `+0x1C` (`0x360FF0`).
- **FlexBridge**: `+0x9C` itself (`0x361020`), `+0x134` takes the query (1, `0x361028`), `+0x164` has moving bounds (1, `0x361030`), `+0x16C` them (`+0x90`, `0x361038`).
- **The flex rails** (base `0x48FA40`): `+0x154`, `+0x15C`, `+0x17C`, `+0x184` stubs (`0x361040`–`0x361058`), `+0x18C` 0 (`0x361060`); `+0x174` 1 for every flex rail (`0x361068`: what `rail_step` keeps at `Rider+0x5AC`); FloatRail's `+0x18C` node k's `+0x44` (`0x361070`, 0x50 a node), SpringRail's node k's `+0x54` (`0x361088`, 0x60 a node).
- **Floating** (`0x48F1C8`): `+0x9C` `+0x2C` (`0x361230`), `+0x164` 1 (`0x361238`), `+0x16C` the ModifierBlock's motion bounds or `+0x78` (`0x361240`), `+0xD4` 1 (`0x361278`), `+0xDC` and `+0xEC` its matrices `+0x74` (`0x361280`, `0x3612C8`, updated first when moved), `+0x19C` the rest matrices about its matrix into `+0x74`, the moved bit cleared (`0x361320`).
- **Particle modifiers**: the list (`0x490CB0`) destroy `0x360760` (its vtable, `link_remove`, freed), `+0x14` 1 (`0x3607B0`), `+0x24` stub (`0x3607C0`); the emitter's `+0x24` (`0x490CE0`, `0x360740` → `0x370748`); the base (`0x490C68`) `+0x14` 1, `+0x1C`, `+0x2C`, `+0x34`, `+0x3C` stubs (`0x3607B8`–`0x3607D8`); the kinds (`+0x14`): ParticleModifier 1 (`0x3607E8`), DynamicParticle 2 (`0x3607F0`), Halo 3 (`0x360800`). Unreferenced getters of `[gp+0xF1C]` and `[gp+0xF24]` follow.
- **Unreferenced wrapper helpers** (`0x3608B0`, `0x360998`–`0x360AD8`, no caller): the ModifierBlock's motion modifier's `+0x84`, whether it has a UV scroll or a TexFlip, the TexFlip's draw table or the model's, the UV scroll's texture matrix, and each of the block's frees (motion, UV scroll, TexFlip, Boost, `modifiers_step`, the particles, `modifiers_reset`).
- **The managed base** (`0x491870`) and the SkyBox (`0x48E978`): `+0x14`, `+0x1C`, `+0x24`, `+0x2C`, `+0x64`, `+0x6C` stubs, `+0x34`–`+0x54` 0 (`0x3601E8`–`0x360248`); `+0x14` of RailMan and the typed members (`0x360250`: RailMan has no tick) and `+0x24` of RailMan and the classes without a draw (`0x360258`) nothing.

## What other docs get wrong

Noted here, not edited there:

- [scripts.md](scripts.md), *Modifiers* (*The UV scroll*): "Its set property (`0x35F5F8`) takes keys 0xC9, 0xCA and 0xCC": it takes 200–205 in pairs (speed v and u, run and rest, offset u and v), each within a range.
- [scripts.md](scripts.md), *The object classes*: Hide's and RestoreNode's tick "a stub (`0x3603B0`)": `0x3603B0` calls the object's `+0x7C`, which for them returns 1; the effect is the same.
- [scripts.md](scripts.md), the class table: AnimDelta and AnimCombo are no longer "not read" (above). The row `0x357F30`–`0x3586F8` ("RailMan: its member, new, load, destructor, every rail back on, save"): `0x357F30` and `0x357F80` are the modifier root's load and save of its word, not RailMan's; `0x3581C8` turns back on only one location's rails.

## For the port

- **SplineModifier's turn** (native 19): the game's 0.017453294 (`0x3C8EFA36`, `gp−0x2A6C`), one ulp over Rust's `to_radians`, ported (2026-10-12).
- **Native 28's other keys**: no retail call site passes them (the four calls in `bam.ssb` pass the AnimObject's 102, 103 and 105, scanned 2026-10-12), so nothing to port.
- **Moving rails** (`ssx3_race::scripted`, `Rails::attached`): model object −1 now follows the instance's own matrix (`Runtime::root_matrix`), as `railmod_rest_inverse` has it (2026-10-12). The motion is `now × rest⁻¹` (a full inverse of its scaled matrices: the same carry as the game's rigid one). Since 2026-10-20 the port searches each cubic segment through that matrix as `railmod_nearest` does (`Cubic::moved`, `Cubic::nearest_in`: no segment box, no distance limit), where its entry is met: the entry's box (`Runtime::railmod_box`: the instance's box, or the object's moving bounds, ± 100 cm) filed by its cell, a near set taking it where the cell test isn't outside (`Rails::railmods_near`, `NearSet::has_railmod`); the sampled points still move for the tools (`rail-magnet`).
- Nothing else in this range acts in a race: AnimCombo, AnimDelta, TexFlip are never made from the scripts, and the loads and saves serve only the save states.

## Functions

| address | name | status | what it does |
|---|---|---|---|
| `0x357F30` | `modroot_load` | read | The modifier root from a stream: its word. No caller. |
| `0x357F80` | `modifier_save_word` | read | The modifier root's `+0x34`: its word saved. |
| `0x357FB8` | `railman_new` | read | RailMan: a managed member of type 0x12, 128 empty slots. |
| `0x358050` | `railman_load` | read | The slots back, each listed rail off again. |
| `0x358130` | `railman_destroy` | read | Every listed rail back on; `[gp+0xF68]` cleared. |
| `0x3581C8` | `railman_unload_location` | read | A location's listed rails back on. |
| `0x3586F8` | `railman_save` | read | Member, 0x200 bytes. |
| `0x358748` | `animcombo_new` | read | AnimCombo from native 5's record (unused). |
| `0x358878` | `animcombo_load` | read | AnimObject's load, 0x18 bytes, the snapshot again. |
| `0x358918` | `animcombo_destroy` | read | Matrices freed, the AnimObject's destructor. |
| `0x358980` | `animcombo_step` | read | `+0x7C`: the AnimObject's tick, or the combo's clock to its end. |
| `0x358A58` | `animcombo_rail_motion` | read | `+0x154`: zero motion. |
| `0x358A98` | `animcombo_set_property` | read | Key 130 starts the combo; others the AnimObject's. |
| `0x358AF8` | `animcombo_snapshot` | read | The animators' matrices copied. |
| `0x358B90` | `animcombo_wrapped_end` | read | `object_wrapped_end` unless finished. |
| `0x358BB8` | `animcombo_save` | read | AnimObject's save, 0x18 bytes. |
| `0x358C08` | `animcombo_sample` | read | `+0x1A4`: the pose, premultiplied by the snapshot while combining. |
| `0x358CF0` | `animdelta_new` | read | AnimDelta: an AnimObject with a playing budget (unused). |
| `0x358D38` | `animdelta_load` | read | AnimObject's load, the budget. |
| `0x358D98` | `animdelta_step` | read | `+0x7C`: plays while the budget lasts. |
| `0x358E98` | `animdelta_set_property` | read | Key 140 adds frames to the budget. |
| `0x358ED8` | `animdelta_save` | read | AnimObject's save, the budget. |
| `0x358F28` | `splinemod_new` | read | SplineModifier from native 19's record; one `rand_range` draw. |
| `0x3590A0` | `splinemod_load` | read | 0x50 bytes, the spline reference. |
| `0x359150` | `splinemod_set_speed` | read | km/h × 27.777779 into `+0x48`. |
| `0x359980` | `splinemod_set_property` | read | Keys 400 speed, 401 go, 402 reverse. |
| `0x3599F8` | `splinemod_save` | read | 0x50 bytes, the reference. |
| `0x359BE0` | `multispline_load` | read | From a stream: copies claimed from the pool, placed. |
| `0x359D18` | `multispline_destroy` | read | Copies out of the grid and back to the pool. |
| `0x359DF0` | `multispline_alloc` | read | Matrices, copy records, copy list. |
| `0x359EB8` | `multispline_take_copies` | read | A pool instance a copy. |
| `0x35A018` | `multispline_set_speed` | read | km/h × 27.777779 into `+0x14`. |
| `0x35A0A0` | `multispline_place_slot` | read | `+0x1C`: the placing (`0x35A6E8`). |
| `0x35A248` | `multispline_copies_unlink` | read | Each copy k ≥ 1 out of the grid. |
| `0x35A598` | `multispline_hold` | read | `+0x34` up. |
| `0x35A5A8` | `multispline_release` | read | `+0x34` down. |
| `0x35A5B8` | `multispline_instance_matrix` | read | `+0x9C`: the object's or the copy's matrix. |
| `0x35A628` | `multispline_instance_matrices` | read | `+0xBC`: rest matrices for its instance or a copy. |
| `0x35A6B8` | `multispline_update_pose` | read | `+0x24`: the object's `+0x19C`. |
| `0x35B070` | `multispline_save` | read | 0x34 bytes, reference, instance, the copies' indices. |
| `0x35B138` | `raillist_push_front` | read | A link at the head. |
| `0x35B158` | `raillist_push_back` | read | A link at the tail. |
| `0x35B198` | `raillist_remove` | read | A link out, cleared. |
| `0x35B550` | `railmod_load` | read | RailModifier from a stream; its item in, its segments out of the grid. |
| `0x35B838` | `railmod_destroy` | read | Its item out, the segments back in, unlinked. |
| `0x35BB08` | `railmod_bounds` | read | The object's moving bounds ± 100 cm. |
| `0x35BBB0` | `railmod_rest_inverse` | read | The rest matrix inverted (rigid); the grid item. |
| `0x35BFA8` | `railmod_update` | read | `+0x1C`: bounds, the item moved in the grid. |
| `0x35C008` | `railmod_save` | read | 0x30 bytes, the instance. |
| `0x35C068` | `railmod_motion_matrix` | read | Rest inverse × the model object's matrix now. |
| `0x35C160` | `railmod_nearest` | read | Nearest point on a moving rail: chords, then golden section. |
| `0x35CAA8` | — | read | RailModifier `+0x24`: nothing. |
| `0x35CAB0` | `body_new` | read | The rigid body's constructor: returns itself. |
| `0x35D4C8` | `body_save` | read | 0x50 bytes. |
| `0x35D500` | `body_load` | read | 0x50 bytes. |
| `0x35DA38` | `rollermod_load` | read | RollerModifier from a stream, rebuilt as `rollermod_new`. |
| `0x35DCA8` | `rollermod_save` | read | Body, 0x28 bytes, the instance. |
| `0x35E850` | — | read | RollerModifier `+0x1C`: nothing. |
| `0x35EB80` | `texflip_new` | read | TexFlip from native 22's record (`rand_clock` for a random frame). |
| `0x35EC70` | `texflip_load` | read | 0x18 bytes, the instance, built. |
| `0x35ECE0` | `texflip_build` | read | The draw table of material copies. |
| `0x35EE40` | `texflip_set_frame` | read | The frame, held below the count; applied. |
| `0x35EE70` | `texflip_apply` | read | Each animated material's copy takes the frame's texture. |
| `0x35EED8` | `texflip_tick` | read | Phase, frame steps, the blink modes. |
| `0x35F060` | `texflip_set_property` | read | Keys 300 rate, 301 frame, 302 next. |
| `0x35F150` | `texflip_save` | read | 0x18 bytes, the instance. |
| `0x35F250` | `uvscroll_load` | read | 0x50 bytes. |
| `0x35F5F8` | `uvscroll_set_property` | read | Keys 200–205: speed, run and rest, offset. |
| `0x35F860` | `uvscroll_save` | read | 0x50 bytes. |
| `0x35F898` | `debug_print_stub` | read | Variadic, empty. No caller. |
| `0x35F8D8` | `modifiers_static_init` | read | The basis tables (Catmull-Rom at `0x4FF4C0`), the managed list head. |
| `0x3601E8`, `0x3601F0`, `0x3601F8`, `0x360200`, `0x360208`, `0x360210`, `0x360218`, `0x360220`, `0x360228`, `0x360230`, `0x360240`, `0x360248`, `0x360250`, `0x360258`, `0x360260` | — | read | The managed bases' and object base's stubs (above). |
| `0x360268`, `0x3602C8`, `0x360308`, `0x360348` | — | read | Object base: is-type; serial ≤, =; the serial. |
| `0x3603B0` | `object_tick_step` | read | Object base `+0x14`: its own `+0x7C`. |
| `0x3603D8`, `0x3603E0`, `0x3603E8`, `0x3603F8`, `0x360400`, `0x360408`, `0x360410`, `0x360418`, `0x360420`, `0x360428`, `0x360438`, `0x360448`, `0x360458`, `0x360460`, `0x360468`, `0x360470`, `0x360478`, `0x360488`, `0x360490`, `0x360498`, `0x3604A0`, `0x3604A8`, `0x3604B0`, `0x3604B8`, `0x3604C0`, `0x3604C8`, `0x3604D0`, `0x3604D8`, `0x3604E0`, `0x3604E8` | — | read | Object base stubs: location, the instance's matrix, 0s and 1s (above). |
| `0x3604F0`, `0x360538`, `0x360580` | — | read | DeadNode, Hide, RestoreNode destructors. |
| `0x360518`, `0x360520`, `0x360528`, `0x360530`, `0x360560`, `0x360568`, `0x360570`, `0x360578`, `0x3605A8`, `0x3605B0`, `0x3605B8`, `0x3605C0` | — | read | Their end, property and touch stubs; Boost's `+0x18C`/`+0x194`. |
| `0x3605C8` | — | read | The modifier base's destructor. |
| `0x3605F8`, `0x360600`, `0x360608`, `0x360610`, `0x360618`, `0x360620`, `0x360628`, `0x360630`, `0x360638`, `0x360640`, `0x360648`, `0x360650`, `0x360658`, `0x360668`, `0x360670`, `0x360678`, `0x360680`, `0x360688`, `0x360690`, `0x360698`, `0x3606A0`, `0x3606A8`, `0x3606B0`, `0x3606B8`, `0x3606C0`, `0x3606C8` | — | read | The modifier base's stubs (above). |
| `0x3606F0`, `0x360720`, `0x360728`, `0x360730`, `0x360738` | — | read | The modifier root: destroy, stubs, its word, 0. |
| `0x360740`, `0x360760`, `0x3607B0`, `0x3607B8`, `0x3607C0`, `0x3607C8`, `0x3607D0`, `0x3607D8`, `0x3607E8`, `0x3607F0`, `0x360800` | — | read | Particle modifiers: the emitter's `+0x24`, the list's destructor, the kinds 1–3, stubs. |
| `0x360808`, `0x360858` | — | read | The rail list base: destructor, stub. |
| `0x360868`, `0x360890`, `0x360898`, `0x3608A0` | — | read | Wrappers: second pass (moving bounds), stub, takes modifiers, moved bit cleared. |
| `0x3608B0`, `0x360998`, `0x3609E8`, `0x360A10`, `0x360A38`, `0x360A60`, `0x360A88`, `0x360AB0`, `0x360AD8` | — | read | Uncalled ModifierBlock helpers through an object. |
| `0x360B00`, `0x360F98`, `0x361818` | — | read | Object, Debounce, Particle destructors (`wrapper_destroy`). |
| `0x360B28`, `0x360B30`, `0x360B48`, `0x360B58`, `0x360B60`, `0x360BA8` | — | read | The animated base: step 1, time × 30, rate 0, matrices. |
| `0x360C18`, `0x360C38`, `0x360C60` | — | read | AnimObject: itself, the rate's sign, done. |
| `0x360C68`, `0x360CA0`, `0x360CD0`, `0x360D10`, `0x360D58`, `0x360D88`, `0x360DC8`, `0x360E08` | — | read | Animator kinds: constructors (uncalled), destructors, the identity. |
| `0x360EC8`, `0x360F20`, `0x360F28` | — | read | AnimTeeter: destructor, itself, its step's sign. |
| `0x360F50`, `0x360F80`, `0x360F88`, `0x360F90` | — | read | BoostModifier: destructor, 1, stubs. |
| `0x360FC0` | — | read | Debounce's touch: nothing. |
| `0x360FC8`, `0x360FF0`, `0x360FF8` | — | read | Conveyor destructor and `+0x9C`; Counter destructor. |
| `0x361020`, `0x361028`, `0x361030`, `0x361038` | — | read | FlexBridge: itself, query, moving bounds. |
| `0x361040`, `0x361048`, `0x361050`, `0x361058`, `0x361060`, `0x361068`, `0x361070`, `0x361088` | — | read | Flex rails: stubs, `+0x174` 1, node fields. |
| `0x361230`, `0x361238`, `0x361240`, `0x361278`, `0x361280`, `0x3612C8`, `0x361320` | — | read | Floating: bounds, matrices, pose update. |
| `0x361390`, `0x3613C0`, `0x3613C8`, `0x3613D0`, `0x3613D8`, `0x3613E0`, `0x3613F8`, `0x361400`, `0x361408` | — | read | PositionModifier's slots. |
| `0x361450`, `0x361480`, `0x361490`, `0x361498` | — | read | ParentModifier's slots. |
| `0x3614A8`, `0x3614D8`, `0x3614E8`, `0x3614F0`, `0x3614F8`, `0x361510`, `0x361518`, `0x361520`, `0x361528` | — | read | Magnet's slots. |
| `0x361570`, `0x3615A0`, `0x3615A8`, `0x3615C0`, `0x3615C8`, `0x3615D0`, `0x3615D8` | — | read | Slide follower's slots. |
| `0x3615E0`, `0x361610`, `0x361618`, `0x361620`, `0x361628`, `0x361640`, `0x361648`, `0x361650`, `0x361658`, `0x3616A0` | — | read | SplineModifier's slots. |
| `0x3616B8`, `0x3616D8`, `0x3616E0`, `0x3616E8`, `0x361738` | — | read | MultiSplineModifier's slots. |
| `0x361740`, `0x361770`, `0x361778`, `0x3617A0`, `0x3617C8`, `0x3617E0`, `0x3617E8`, `0x3617F0`, `0x3617F8`, `0x361800`, `0x361808` | — | read | RollerModifier's slots (done at 17 s, kick again). |
| `0x361840` | — | read | RailMan's location: −1. |
| `0x361850`, `0x361858` | — | read | AnimCombo: itself, the direction. |
| `0x3618A8`, `0x3618D0` | — | read | AnimDelta: destructor, itself. |
| `0x3618D8` | — | read | `.ctors` entry: `modifiers_static_init(1, 0xFFFF)`. |
