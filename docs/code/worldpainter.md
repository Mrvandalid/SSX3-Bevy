# World triggers and the WorldPainter (`0x2B4000`–`0x2C8000`)

First pass (PLAN.md Phase A, 2026-10-06). The area holds two systems the game reads by position, and some unrelated code after them:

- **The world triggers** (`WorldTriggerManager`) are positional **sounds and nothing else**: volumes around world instances whose weight sets a sound's volume, plus the sound an instance makes when a rider touches one of its parts. They come from the kind-13 blocks of `bam.ssb` and the table `data/config/watrig.adl`. No camera, speech, effect or race event is started from here; the camera's triggers are a separate system ([camera.md](camera.md), kind 17).
- **The WorldPainter** (`cWorldPainterMan`, `WorldPainterQuery`) is a 2D map per location (kind-15 blocks) of 14 kinds of settings: music, mix, ambience, speech, camera, fog, light glow, screen tint, sky box, sun, surface, lighting, weather, danger. The audio asks for music, mix and ambience at each player's position every tick; the effects ask for the rest.
- After `0x2C1FF0`: a UTF-16 string library, the PS2 memory card layer, threads and mutexes, the console's settings and clock (skimmed, below). Before `0x2B4830`: the tail of the audio module.

## The trigger infos: `data/config/watrig.adl`

`wtrig_load_infos` (`0x2B5740`, from the manager's constructor) loads it whole: gp+0x780 (`0x4A31F0`) holds the path (`0x482EE0`), `0x317C60` checks for the file and `0x3E1E40` loads it. `WATRIG.ADB` is the same table big-endian (its first byte is 1); the PS2 reads the `.adl`.

Header: u8 0 (anything else and the file is refused), 3 pad bytes, f32 1.2, u32 the record count (92). Then the records, each starting with a u32 type, and entered into a table of 8-byte entries (type, record pointer, tag `m_aTriggerInfoInstances`) from index 2: **an info's id is its index + 2**, and ids 0 and 1 are left empty.

| Type | Words | Content | In the file |
|---|---|---|---|
| 1 | 6 | u32 type, u32 **gated**, u32 **synced**, u32 0, u32 **bank**, u32 **slot** | 39 |
| 2 | 14 | type, gated, synced, ?, bank, then four slots (`+0x14`–`+0x20`), three weights (`+0x24`–`+0x2C`), ?, the weights' total (`+0x34`): one slot picked at random | none |
| 3 | 12 | type, gated, synced, ?, a 32-byte **ambience name** (`C_Gen_01`, `Birds_Falcon`, `Waterfall1`, `Coyote`, `Trafficloop`, `PoliceRadio`, `PartyLodge`, `CaveWind`…) | 52 |
| 4 | 4 | type and three zeros | 1 (id 77) |

**What an info asks for** (`wtrig_info_get`, `0x2B60F8`, with the id, it fills a bank, a slot and a flag): type 1 its bank and slot; type 3 "bank" 3 and slot 0 (the name decides); type 2 its bank and one of its four slots, chosen by a random number (`0x2ADC88`, & 0x7FFF, scaled by the total) against the cumulative weights; any other type (4, and the empty ids 0 and 1) goes to `wtrig_info_special` (`0x2B6278`, unless the caller says not to: `wtrig_info_is_stream` does): for id 77 (0x4D) it sets the flag and returns what `pa_rider_line` (`0x2A31F8(sound, 0, 1, view)`, the PA's line on a rider, [sound.md](sound.md) *Speech*) returns, so a refused line clears the record and asks again next frame; for others it fails. An id past the table fails.

The banks are the world's sound banks ([sound.md](sound.md)): 2 MOUNTAIN (30 infos, slots 0–112: the impact sounds below), 5 CROWD (ids 41, 42, 43, slots 0, 1, 2), 8 (ids 45, 46, 48, 78, 89; slots 45–48 and 125) and 9 (id 93, slot 155). Banks 8 and 9 are the location's own (2026-10-08): each location's kind-20 blocks (`.ssb`, rid 0 and 1) are `BNKl` banks the stream hands to `0x2869D0`, which loads rid r into bank 8 + r and notes the location (`+0x6C78` + 4r); `0x286A40` unloads it when that location's block goes, only if it is still the one loaded (stopping the zone loop and the bank's voices first). So banks 8 and 9 hold the location streamed in last. Their slot counts run 9–49 (bank 8) and 1–47 (bank 9); the library refuses a slot past the count (`0x3B6370`, −8), so ids 89 (slot 125, location 24) and 93 (slot 155, location 11) play nothing, and id 45's impact (slot 45) only with location 16's bank 8 (49 slots) loaded. **No record sets gated or synced**: both features below are unused by the shipped data.

## The sound-trigger blocks (kind 13)

One block per location (49; six are empty: locations 0, 10, 17, 26, 34, 47). Header: u8 0 (checked), 7 pad bytes `0xCC`, f32 (1.24; −1.0 on the empty ones; not read by the code seen), u32 the entry count. Then the entries, 24 bytes each, then their data:

| Entry | |
|---|---|
| `+0x00`, `+0x04` | two hashes in the file; at run time `+0x00` is the octree's link |
| `+0x08` | set to 5 (the octree entry type) when inserted |
| `+0x0C` | the instance (as a u32: location in the low byte, the index above; −1 none), linked to the instance's pointer |
| `+0x10` | the data's offset in the block, linked to a pointer |

The data: u32 **n**, u32 the **volume count**, then n u32 **impact infos** (one per part of the instance's model, below; 40 of the 29,013 entries with an instance have a different count, mostly one short, and none has none), then the volumes:

| Volume type | Words | Content |
|---|---|---|
| 0 sphere | 7 | type, info id, offset (vec3, from the instance's position), radius, falloff curve (a float, truncated) |
| 1 ellipsoid | 12 | type, id, offset, three radii, an axis (vec3), curve |
| 2 cone | 12 | type, id, offset, radius, direction (vec3), distance curve, the cosine of the half-angle, angle curve |
| 3 sphere, fixed fade | 6 | type, id, offset, radius |

On the disc: 29,804 entries (2,449 on location 8), 297 with volumes: 299 spheres and one ellipsoid (location 24, `PartyLodge`: radii 39.5, 74.5 and 51.8 m); no cones or fixed spheres. Sphere radii run 15–191 m (median 83 m); 295 use curve 2 (linear), three curve 1, one curve 0. The ids they name: the CROWD infos 41–43 on 149 volumes, ambiences on most of the rest, id 77 on five, ids 89 and 93 on three. Ten entries with volumes have no instance and are never inserted.

**Loading** (`wtrig_block_load` `0x2B6830`, from the stream's block loader `0x3AA9B8` with the GameModule's view set): `wtrig_block_link` (`0x2B6878`) resolves each entry's instance through the world's location table (gp+0x16E0) and gives the instance a back-link at `+0x8C`, then `wtrig_insert` (`0x2B7040`) puts each entry with an instance and a volume into the world's octree, in entry order: its box (`wtrig_bounds`, the union of its volumes' boxes, `wtrig_volume_bounds`, about the instance's position at `+0x40`; the union starts from a low of 10,000 and a high of −10,000, gp−0x454C and gp−0x4548, so a box lying past ±100 m of the instance on an axis is stretched back to it), the cell for the box (`octree_key` `0x3289F0`, [world.md](world.md)), the root chosen by the cell's signs, type 5, pushed at the head of the node's list. `wtrig_block_unload` (`0x2B6858`, from `0x3AAFE8`) takes them out (`wtrig_remove`: empty nodes freed, `wtrig_views_forget` clears them from both views' lists).

A volume's box is centre ± radius; the ellipsoid's is centre ± (axis·r₀ + side·r₁ + up·r₂) with the signs kept, which is too small on any axis where the three terms' signs differ (the PartyLodge box reaches 35 m on y, the ellipsoid 64 m).

**The world's octree** (the GameModule's `+0x20`; shared with the camera's triggers, type 4): eight roots of 0x14 bytes at its start (u32 level, x, y, z, then the node), one per octant (x < 0 adds 0x50, y < 0 0x28, z < 0 0x14); `+0xA0` counts removals. A node: eight children (`+0x00`–`+0x1C`, child bit 4 x, 2 y, 1 z) and its entries at `+0x28` (a list: `+0x00` next, `+0x08` type, `+0x0C` the object, `+0x10` the data). A cell at level L is 2^L cm on a side.

## Each tick: finding the volumes a player is in

`wtrig_update_view(views, position, view)` (`0x2B7570`; from `gamemodule_tick` step 6, once per view in the GameModule's view list `+0x84` (`+0x04` the views, `+0x10` their count), with the view's `+0x20`). An uncalled near-copy of the tick (`0x244D38`) calls it the same way.

**The view set** (the GameModule's `+0x4C`, two blocks of 0x120 bytes, `wtrig_views_init` `0x2B67C8`): `+0x000` the count, `+0x004` up to 67 entries (no bound is checked), `+0x110` the position at the last gather (its w 0 until the first).

The view's position is its camera object's eye (`+0x20`, the drawn camera: `cam_object_update` writes the eye there and the view matrix at `+0x40`, which the listener reads), not the rider.

1. **Gathering** (`wtrig_gather_view`, `0x2B72F8`): the old list is kept while the view is within 10 cm of where it last gathered (≤ 10.0), judged only when the stored position's w is non-zero (the whole vec4 is kept, so a view whose position has w = 0 gathers every tick; not checked which). Otherwise the list is emptied and each of the octree's eight roots searched in turn (`wtrig_octree_gather`, `0x2B8120`): a cell holds the point when it lies within the cell grown by 0.2 of its side (`0x49E53C`) on every face (bounds included); such a cell's type-5 entries join the list (last inserted first), then its children are searched in the order 0, 4, 6, 2, 3, 7, 5, 1 (child 4·x + 2·y + z), children of a level-11 cell excepted (so the smallest cells searched are 2048 cm). Since a cell grown by 0.2 holds its children grown by 0.2, an entry is listed exactly when the view lies in its key's cell grown by 0.2. `wtrig_octree_gather_all` (`0x2BAAF8`, a whole subtree) is reachable only by a test result the gather never produces.
2. **Testing** (`wtrig_test_volumes`, `0x2B7630`, for each listed entry): each volume's centre is the instance's position (`+0x40`) plus its offset, d the vector from it to the view; an entry may have at most four volumes (their pointers go in a four-slot array on the stack, unchecked). A volume the view is in reports its **weight**:
   - sphere: |d| < r; weight = curve(|d| / r);
   - ellipsoid: s = Σ (d·eᵢ / rᵢ)² over the axis, side = (0, 0, 1) × axis normalised, and axis × side, a zero radius dropping its term; s < 1; weight = curve(s), the squared distance;
   - cone: |d| < r and d̂·direction > the cosine; weight = curve₁(|d| / r) × curve₂(angle / half-angle), the angles from `asin` (`0x31BBF0`) as π/2 − asin;
   - fixed sphere: |d| < r; weight 1 when |d| ≤ 0.9, else (1 − |d|) × 10. The distance is in cm, not divided by the radius, so the weight is negative past 0.9 cm: a bug, harmless since no volume uses the type.
3. **The falloff curves** (`wtrig_falloff`, `0x2B7FE0`, t from 0 at the centre to 1 at the edge): 0 → 1 − t²; 1 → 1 − t / (1.5 − t/2); 2 → 1 − t; 3 → u / (1.5 − u/2) with u = 1 − t; 4 → (1 − t)²; 5 → 1 up to t = 0.7, then (1 − t) × 3.333; others 0.
4. **Reporting** (`wtrig_touch_instance`, `0x2B5990`, unless the manager's `+0x334` is clear): the record for this instance, volume and view (`wtrig_find_instance`) gets the new weight; else a free record (`wtrig_alloc_instance`; there are 40, and a full table returns null, which is written through) starts with the instance, volume index, info id, weight, view, the volume's centre and whether it is positional (1, but 0 for the fixed sphere). Either way it is marked touched (`+0x34`).

## Each frame: playing them

**The manager** (0x344 bytes, `WorldTriggerManager`; `wtrig_manager_create` `0x2B4830` from `0x228318` keeps it at gp+0x2264, `0x4A4CD4`; destroyed by `0x2B4870` from the game manager's shutdown):

| Field | |
|---|---|
| `+0x000` | the records: 40 of 0x70 bytes (`m_aWorldTriggerInstances`) |
| `+0x004`–`+0x320`, `+0x324` | the enabled instances (up to 200) and their count |
| `+0x328` | the instance the last impact played on |
| `+0x32C`, `+0x330` | the last instance looked up in the enabled list, and the answer |
| `+0x334` | triggers on (1; `wtrig_set_enabled` `0x2B6678`, from the audio's `0x289170`) |
| `+0x338`, `+0x33C`, `+0x340` | the watrig file, the info table, the info count + 2 |

**A record** (`wtrig_instance_init` `0x2B4898`):

| Field | |
|---|---|
| `+0x00` | 1 live, 0 free |
| `+0x04`, `+0x08`, `+0x0C` | the instance, the volume's index, the info id |
| `+0x10` | the weight |
| `+0x14` | positional |
| `+0x20` | the volume's centre (vec3), `+0x2C` 1.0 |
| `+0x30` | the sound's handle: −1 not started, −9999 nothing to keep |
| `+0x34` | touched since the last frame |
| `+0x38` | a CROWD sound (the info's bank is 5) |
| `+0x3C` | the view |
| `+0x40` | the ambience's name (32 bytes) |
| `+0x60`, `+0x64` | the bank and slot |
| `+0x68`, `+0x6C` | the instance object's last time (−1 at first) and whether it went back |

**`wtrig_instances_update`** (`0x2B5AA0`, from the GameModule's draw `0x22AFF8` and from `0x22C820`; nothing while the sound object's `+0x5FB0` is set): each live record not touched since the last frame is released (its ambience name passed to the audio's `0x29B688`; `wtrig_instance_stop`: the voice stopped (`0x2AD318`) or the crowd sound (`0x2A7000`), both with 0.25, and the record cleared). A touched one goes to `wtrig_instance_play`; then the touched flag is cleared. `wtrig_keep_all` (`0x2B6790`, from the audio's `0x29CB98`) marks every live record touched.

**`wtrig_instance_play`** (`0x2B4960`). Not started yet:
1. A non-CROWD record whose instance and volume already play for the other view is cleared (`wtrig_volume_live_elsewhere`): one sound for both players. CROWD sounds play per view.
2. The info is looked up; if that fails, the record is cleared; if it set the flag (id 77), the handle becomes −9999 and nothing more happens until the view leaves the volume.
3. **An ambience** (type 3) plays only for the view of the focused rider (`0x285AC0`, its `+0x870`), and only while no live record with another id has a name (`wtrig_count_other_named`): one ambience at a time. The record takes the info's name and the audio finds its bank and slot by name (`0x29B540`); while that fails it tries again next frame.
4. **Gated** infos (word 1) play only on an instance in the enabled list (`wtrig_instance_enabled`), where an impact sound puts an instance (below). **Synced** infos (word 2) wait for the instance's object to restart its loop (`wtrig_object_looped`, `0x2B66E0`: the object's time, its vtable `+0xF4`, went down on the previous frame and up on this one), else −9999.
5. **A CROWD sound**: a request frame (`sound_push_frame`, `0x2A7190`) with the volume weight × 127 (the request's byte clamped 0–127), mix level 5 (`sound_mix_scalar`), the record's centre as its position when positional with **no attenuation** (`+0x24C` = 1) and `+0x254` = 0, the view, handed to the view's crowd instance by `0x2A73A0(sound, slot)` (below, *The crowd's sources*); its handle is the source's index << 8 | the view, −1 (try again next frame) when the instance has 15 sources. **Any other**: a request frame (the defaults: echo 100, 0, 90, 50, reference 127, no distances) with the bank and slot, the same volume, mix, position, no attenuation and view, started by `sound_start`. A placed request starts at level 0 (`sound_start` zeroes the frame's volume and hands the volume to the voice, whose first 3D update sets it); with no attenuation the 3D update skips the cutoff and the falloff and keeps only the direction and the doppler, the volume clamped 0–127 (`voice_update_3d`, `0x2AC590`). A failed start leaves the library's error as the handle: nothing more until the view leaves.

Already started: a synced info whose object restarted its loop stops the sound (0.1) and starts it again. Otherwise only the volume follows the weight: a CROWD sound's through `0x2A7068(handle, weight × 127)` (the source's volume, `0x2A5A00`), another's by finding the voice (`0x2AD278` on the voice list `+0x1D8`; nothing once it has ended) and setting its `+0x64`; neither is clamped here. A stop with 0.25 (`0x2AD318` → `0x2AC8A8` → the library's `0x3B8080(voice, 25, −1)`) is the same 25-tick fade as a plain stop.

**The crowd's sources** (read 2026-10-08; [sound.md](sound.md), *The crowd*). The crowd (`[gp+0x620]`, the sound object's `+0x18`) has an instance of 400 bytes per view; a CROWD record is a source of its view's instance. `0x2A5A30(instance, voices, slot)`: with fewer than 15 sources, the first free source takes the frame's position pointer and volume; a voice record (three at `+0xE0`, 0x30 bytes: the slot, the voice, the users, `+0x10` the place, `+0x20` its index) already playing that slot takes it as another user; else a free one takes the slot and starts it (bank `+0xD8`, CROWD 5 from `crowd_create`; the place; the source's volume; the first source's mix; no attenuation; the instance's view, both set by the first source; the callback `0x4A3098` → `0x2A74D0` → `0x2A65D8`, the cheer's pitch bend). `0x2A6018` (from `0x2A7000`) removes a source; its voice's last user stops it with the fade. **Each audio frame** (`sound_emitter_update` `0x2A4BB0`, from `crowd_tick`): the sources in order, the first giving the place and the loudest volume, each further one moving the place toward its own by its volume / (the loudest so far + its volume) and adding a quarter (`>> 2`) of the quieter of the two to an extra; with one voice in use that voice takes the place and the loudest + the extra, with more each voice the same over its own sources; a voice that has ended is started again, else its `+0x64` set. The rest of the update plays the cheers, falls and anticipation (MIDI sequences, `0x2A8178`, at the instance's place and volume) and bends the voices' pitch while a cheer's ATTACK + DECAY runs (`0x2A65D8`).

`wtrig_reset` (`0x2B65F8`, from the GameModule's leave `0x22FA88` and enter `0x230040`) stops every record and empties the enabled list; `wtrig_reset_enabled` (`0x2B6628`) empties the list alone (also from the audio's `0x286B48`, `0x286ED8`).

## Impact sounds: a rider touching an instance

The rider's instance contact ([scripts.md](scripts.md), *The rider's contact*) calls the audio's `0x295DB0(sound, rider, instance, part)` after the push for the hit it took, whatever the part's flags, when the instance lacks flag 0x2000; every rider, AI ones too. `0x295DB0` (read 2026-10-08): with the instance's sound-trigger entry (`+0x8C`), the rider (its movement object's `+0x2C`) within 100 m of a view's camera eye (`0x288868(100, sound, place)`: squared distance below (100 × 100)², `0x2887E8` the view's camera object `+0x20`), and no queued sound of category = the instance and sub-index = the part still playing (`sound_category_playing`), it takes the part's impact info (part k of n; part 0's when k ≥ n or the part's id is 0), a volume from the rider's speed (|the movement object's `+0x14`|, the VU's square root straight in, untruncated) through the audio's curve table 0 (`0x445498`: xs 200, 400, 550, 800, 800, ys 33, 70, 100, 127, 127), truncated and held to 0–127, and plays it with **`wtrig_play_info`** (`0x2B5C88`): any info but an ambience (the table's type 3), a request at that volume, mix level 7, at the rider's position (`Rider+0x110`) copied once (`+0x20C`), the rider's view (`sound_view_for_rider`), the default distances (falloff 30 m, no cutoff, attenuated); a started one (handle ≥ 0) is queued (`sound_queue`: the instance, the voice, the voice manager's frame + 1000, 0, the part). On a new instance (`+0x328`) whose volumes name a gated info (`wtrig_instance_has_gated`, from its first four volumes, `wtrig_volume_ids`), the instance joins the enabled list (if not in it and with room, `wtrig_enable_instance`). The queue is the sound object's ring of 200 words (`+0x597C`, set by the constructor), shared with the wall hit, the bumps and punches and the scripts' sounds; a full ring stops its oldest entry's voice.

On the disc the impact ids are MOUNTAIN infos (ids 2–25, 44, 47, 50, 79, 80; the commonest 16, 17, 14, 18), bank-8 infos (45, 48, 78), and once an ambience (35, which plays nothing); 4,665 parts have none.

## The WorldPainter

**The manager** (`cWorldPainterMan`, the world stream's `+0x08`, itself the GameModule's `+0x10`): `+0x00` the location count, `+0x04` a 12-byte slot per location (`wp_man_set_locations` `0x2BAEF8`, from `0x3A6630`): u16 the state (0 none, 1 loading, 2 loaded, 3 linked), u16 1 when the stream owns the memory, `+0x04` a file handle, `+0x08` the block. The stream's block loader hands each location's WorldPainter block over (kind 15, by its layout) (`wp_load_location`, `0x2BB070` → `wp_block_attach`, from `0x3AA9B8`) and the unloader takes it back (`wp_block_detach`, from `0x3AAFE8`). A loader for separate files (`<name>|.swp`, tag `WPFile`, refpack or raw: `wp_file_open` `0x2BB200`, `wp_file_poll` `0x2BB118`) has no callers, and the disc has no `.swp` file.

### The block (kind 15)

`wp_block_link` (`0x2BB318`): u32 the version, 0x10 (else the block is dropped), u32 the layer count (14), then an offset per layer, one per setting type in order (−1 none). A **layer** (`wp_layer_link`): `+0x00` the offset of its quadtree, `+0x04` the record count, `+0x08` the offset of its records, 8 bytes each: u32 the type, u32 the offset of its data (−1 none). Offsets are from the block or the layer and become pointers.

**The quadtree** (a 0x28-byte header, then 8-byte nodes; `wp_quadtree_find` `0x2C1A00`): `+0x00` the scale, `+0x04`, `+0x08` the origin (x, y), `+0x0C` the node count, `+0x14` u16 the root, `+0x18` a leaf used outside the map, `+0x20` the nodes (`wp_quadtree_link`, `0x2C14E8`, points `+0x20` and `+0x24` at `+0x28`). A point gives u = (x − x₀) × scale and v = (y − y₀) × scale, truncated (`cvt.w.s`), which must both lie in 0–0x7FFF as unsigned numbers (a negative one is off the map; −0.5 truncates to 0 and is on it); from the root, a node whose first u16 has bit 0 set is a branch: the child is u16[(u's bit 14) × 2 + v's bit 14] >> 1, and u and v shift left by one (kept to 15 bits); a node with bit 0 clear is a leaf, its `+0x04` the record's index (−1 none). On location 8 the music layer's map is 3.2 km square, the others 2.1 km; leaves run to depth 8. `wp_layer_find` returns the leaf's index, `wp_layer_record` the record (null for −1). The layers' offsets are from the block, the quadtree's, the records' and each record's data from the layer (`wp_layer_link`; a data offset of −1 becomes null). Parsed by `ssx3_formats::world::painter` (`World::painters`, every location's).

On the disc 43 blocks hold layers (the other six are 8 bytes of zeros, the same six locations as kind 13): music, fog, screen tint, sun, lighting and weather on all 43, mix and ambience on 41, light glow 16, camera 8, surface 5, speech 1, sky box 1, danger none.

### The settings

Every record's data starts with a f32 **rate** word, then its values. Each type is a class (14 vtables 0x238 bytes apart from `0x483790` to `0x485468`) whose object (`+0x00` the distance moved since its values last matched, `+0x04` the vtable) keeps each value twice, current then target. The vtables run in reverse type order (`0x483790` is Danger's, `0x485468` MusicTrigger's: type k's at `0x485468` − 0x238 k). Type-specific slots: `+0x204` and `+0x20C` pass its fields, 4 bytes at a time, to a stream object's `+0x0C` and `+0x14` (probably write and read; no caller found), `+0x214` **blend** toward a record, `+0x21C` a hook around the blend (empty in all 14), `+0x224` whether the current values equal a record's, `+0x22C` reset to the defaults (`wp_static_init_defaults` `0x2B8540` fills tables of defaults at `0x4D3518`–`0x4D3894`; not tied to the types yet).

| Type | Name | Record | Values (on the disc) | Asked by |
|---|---|---|---|---|
| 0 | MusicTrigger | 12 | two ints (location 8: (0, 9), (−1, 0), (1, 1), (0, 18), (2, 1)); reset −1, −1 | audio: `0x28D6B0` |
| 1 | Mix | 8 | an int (0 in the records looked at) | audio: `0x2899C0` |
| 2 | Ambience | 8 | an int: the ambient music's map, not the trigger ambiences (−1 nothing, 31 and 32 the Peak 1 and 2 ambient songs, 33 nothing, other values a cue to the playing song: the disc's 26 and 28 are cues; [sound.md](sound.md), *Zones*) | audio: `music_zone_ambience` `0x289720` |
| 3 | Speech | 8 | an int (one record) | none found |
| 4 | Camera | 8 | a float, the far plane (16,000–30,000) | the camera (*The camera setting*) |
| 5 | Fog | 28 | six floats (1.2–10, 3000, 7000–20,000, then a colour) | effects |
| 6 | LightGlow | 32 | seven floats | effects |
| 7 | ScreenTint | 28 | six floats (a colour to multiply, one to add) | effects |
| 8 | SkyBox | 8 | an int (0, 1), blended as a float: only the target copy is meaningful | effects |
| 9 | Sun | 40 | nine values, one an int (location 1: 10.57, 124.9, 0.9 four times, 0, 0.91, 284.7) | effects |
| 10 | Surface | 8 | a float (1.8, 2, 4) | effects |
| 11 | Lighting | 44 | four 8-byte light-set names of `IRR.DAT` copied as they are (record `+0x04`, `+0x0C`, `+0x14`, `+0x1C`, to the object's `+0x08`, `+0x18`, `+0x28`, `+0x38`; getters `+0x12C`, `+0x134`, `+0x13C`, `+0x144`), two floats blended (`+0x24`, `+0x28` to `+0x48`, `+0x50`; getters `+0x14C`, `+0x154`) (`wp_lighting_blend` `0x2BD2D0`: the names copied whatever the factor, the floats by its square); reset (`0x2BDF20`, not a Ghidra function): the four names to the eight bytes at gp+0x2360 (zero: empty, so the default set), the floats to 1.0 and 0.75, the distance to 0. The riders read the first three names (bright, dark, shaded) and both floats (the bright set's share, the rim's strength): [effects.md](effects.md), [render.md](render.md) *Light sets*. On the disc the names are the bright, dark, `TN` and objects' sets of a peak (`APBR1`, `APDK1`, `APTN1`, `AOBR1`; `BPBRG`/`R`/`B`/`Y` coloured variants), the floats 0.6–1.0 and 0.45–0.75 | effects; `rtl_instance_lights` (the fourth name, else the first: [render.md](render.md), *Light sets*) |
| 12 | Weather | 80 | nineteen floats, each blended (defaults 0, 6, 0, 0, 0, 10, 1, 1, 0, 0, 0, 1, 1, 1, 1, 0.06, 1, 1, 1): the snowfall's counts, sizes, gusts, colours and alphas, the wind (3, 4), the breath's temperature (5), the slides' dust (12–14) ([effects.md](effects.md), *The view records*, *Snowfall*) | effects |
| 13 | Danger | 12 | an int and a float | none found |

**The blend** (e.g. `wp_fog_blend` `0x2BCC60`) with a factor f: every value becomes current + (target − current) × f², ints through floats and truncated; the record's values become the targets.

### The query

`wp_query_new(owner, &type)` (`0x2C0780`) makes a `WorldPainterQuery` (0x18 bytes, `wp_query_init` `0x2C0130`): `+0x00` a new object of the type, `+0x04` its vtable (`0x483770`), `+0x08`, `+0x0C` the last (x, y), `+0x10` the type word (type << 8, and the layer in the low byte, the same number), `+0x14` the next query in the list at `0x4A3218`. The type words are statics filled at start-up (`0x2B8540`, `0x2BACD8`, and the effects' own copies at gp+0x24D0 by `0x2F68B0`), 0x000, 0x101 … 0xD0D, eight bytes apart.

**`wp_query_at(query, x, y, f)`** (`0x2C04A0`, the vtable's `+0x14`; it returns the setting object):
1. Unless the object's distance is −99999 (its first query), the horizontal distance from the last (x, y) is added to it; (x, y) is kept.
2. The location is gp+0x788 (`0x4A31F8`), written by the effects step `0x2ED1B8` (the riders' tick phase 9) for view 0 only: the location of the terrain patch that rider stands on, else, while a NIS plays, the event's own ([effects.md](effects.md), `fx_view_step`; ported: `ssx3_race::camera::PainterLocation`). With that location's block linked, layers present, the query's layer present and a record under (x, y) (`wp_layer_record` → `wp_layer_find` → the quadtree) of the query's type:
   - values already equal to the record's (`+0x224`) reset the distance to 0;
   - on the first query, a snap (blend with −1, so f² = 1) and the distance 0;
   - with an explicit f (anything but −99999), a blend by f;
   - else by the record's rate word r: r ≥ 0 and the distance moved ≥ r, a snap and the distance 0; otherwise a blend by −r. The disc's rates are 0 (music, mix, ambience, speech, sky box, some camera and sun records: a snap at once) or −0.03 to −0.18 (the rest: each query closes r² of the gap, 0.0009 to 0.032).
   - A record of another type leaves the object as it is.
   - In order: the equality test zeroes the distance first; then the first query snaps (whatever the rate); then an explicit f; then the rate: r ≥ 0 and r ≤ the distance a snap (blend by 1.0) and the distance 0, else (r < 0, or r > 0 not yet covered) a blend by −r. A positive rate not yet covered would blend by −r, f² = r²; the disc has none.
3. Anything missing (no block, no layer, a leaf with −1) resets the object to its defaults, which for the camera setting also zeroes the distance (so the first query is spent: a later record is blended into, not snapped to, until a restart).

### The camera setting

Type 4's class (vtable `0x484B88`, the tenth of the fourteen, which aren't in type order; object 0x10 bytes): `wp_camera_new` (`0x2BC4C8`): the current and target values 30,000 (`gp−0x42F4`), the distance −99999 (`gp−0x42F0`: a first query to come). Blend (`wp_camera_blend`, `0x2BCBD0`): current = f² × the record's value + (1 − f²) × current, target = the value (read by nothing found). Equality (`0x2BD838`): current == the record's value. Reset (`0x2BDE20`): the distance 0, current 30,000 (`gp−0x42B0`; the target left). Value (`+0x34`, `0x2C11E0`, shared with the base class): a pointer to current. The camera object asks it each tick at its eye for its far plane ([camera.md](camera.md), *The clipping rules*). On the disc: location 1 22,500 (rate 0, a snap), 8 20,000 (−0.1) in a patch round (−2,396 m, 299 m) and 30,000 (−0.05) over the rest of its map, 12 16,000 (−0.18), 18 22,500 (0), 27 18,000 (−0.16), 32 30,000 (−0.08, three records), 36 23,000 (0), 42 20,000 and 21,000 (−0.1) and 30,000 (−0.08). The single-record locations' maps are one leaf.

**Who asks.** The audio (`0x286510`) makes two queries each (one per view) for music (sound object `+0x625C`), ambience (`+0x5FA0`) and mix (`+0x6C80`); the riders' sounds step (`0x2895D0`, riders' tick phase 10) asks them for each player (`Rider+0x870` < 2) at the rider's (x, y), with f = −99999, and hands the objects to `0x28D6B0` (music) and `0x2899C0` (mix) when `0x28D688` allows, and to `0x289720` (ambience) when `0x289710` allows. The effects (`0x2ECD70`, its object at gp+0xA7C) make one query each for camera, fog, light glow, screen tint, sky box, sun, surface, lighting and weather (`+0x00`–`+0x20`); `0x2F4EA8` one for lighting. **After a respawn** (`0x111890`, called from `rider_respawn_at` among others), a state restore (`0x26D918`) and `0x2E4510`, `wp_queries_restart` (`0x2C0110`) sets every query's distance to −99999: the next query snaps. For the sounds' queries that changes nothing: their records' rate is 0 and they ask with no blend, so every answer snaps. Their objects (read 2026-10-11): `wp_music_new` (`0x2BC420`, vtable `0x485468`) starts its four value words at −1, `wp_mix_new` (`0x2BC450`, vtable `0x485230`) its two; ported in `ssx3-game`'s `audio/race_music.rs` (the last values kept over a record of another type, −1 off the map).

A debug view (`0x2BB3E0` → `0x2BB408`, from `0x38F350`) draws the current location's layer (gp+0x13E0) cell by cell (`0x2BB650`) while gp+0x13DC is set.

## Other code in the range

- **The audio's tail** (`0x2B40B0`–`0x2B4818`, 26 functions, all called from the audio area): accessors of the audio's objects (`0x2B4630`, `0x2B46E8`, `0x2B4708`: a field of the current stream), stream helpers (`0x2B4100` builds a stream's path with `%s%s`; `0x2B4348` starts a ready stream through `0x3D2948`; `0x2B4748` reads 0x6400 bytes asynchronously; `0x2B4290` sets up a timed sound). For the audio reader.
- **Out-of-line copies of the audio's request helpers** (`0x2B9060`–`0x2BAA20`, 17 functions, none called): the inline code that pushes a sound request and fills it, emitted once here (`0x2BA3D8` pushes one with a bank and slot and calls `sound_start`).
- `0x2B8E28` is an empty variadic function (a disabled debug print; `voice_start` calls it); the words after it are small accessors Ghidra didn't split.
- **Default methods** shared by the 14 setting classes (`0x2BC228`–`0x2BC418`, 63 stubs, each in all 14 vtables) and a second set in the base vtable `0x4856A0` (`0x2C1180`–`0x2C13A8`, 65; `0x2C1188` its destructor).
- **Static initialisers** (from the list at `0x43CA88`): `0x2BAC10` → `0x2B8540`, `0x2BAE08` → `0x2BACD8`, `0x2C13B0` → `0x2C0898` (2,280 bytes of defaults), `0x2BC208` → `0x2BB960`.
- **A quadtree builder** (`0x2C13D0`–`0x2C1EA0`, `QuadTreeNodeList`, `QuadTreeRemapTable`, `QuadTreeOutputBuffer`): its entry points have no callers; the WorldPainter tool's, left in.
- **UTF-16 strings** (`0x2C21F8`–`0x2C24E8`): length, copy, from and to ASCII, bounded copy, append, `sprintf` (through `0x3DBFA0`) with a wide or an ASCII format. The front end's text uses them (137 callers of `wstr_sprintf`).
- **The PS2 memory card** (`0x2C1FF0`–`0x2C6B08`, `cPS2MemCard`, 0x1500 bytes, `memcard_ps2_create` `0x2C1FF0`): the save directory, `icon.sys`, `PS2D`, the messages `kT_MEM…` (no card, corrupt, no space), a worker thread (`threadstack`), mutexes, `GAMELINK data` and `ISTR data` buffers. `0x2C45E8` (75 callers) is its file operation. Not read.
- **The console's settings** (`console_config_new` `0x2C7168` from `ssx_game_init`, `cPS2ConsoleConfig`; `console_config_read` `0x2C71A0`): the screen shape, the language (0–7, default 1), time and date notation, and the clock (BCD to hour, minute, second, year from 2000, month, day; 2003-10-14 when it can't be read). `0x2C6BC0` (`LOCT`), `0x2C6CA0` and `0x2C6D60` format times and dates (`%02d:%02d:%02d AM`…).
- `0x2C2C40` (4,232 bytes, from the GameModule's `0x22F6A0`) builds a table of floats; `0x2C73E8` (3,208 bytes) is called from the tools area. Not read.

## For the port

- **Triggers (ported 2026-10-08):** `ssx3_formats::world::sndtrig` (kind 13) and `ssx3_formats::watrig`; `ssx3_audio::wtrig` the manager (the gather with each entry's key cell grown by 0.2 and the walk's order, the 10 cm re-gather, the four volume tests and six curves, the 40 records, the frame's start, follow and release, the one ambience for the focused view through bank 3, CROWD records through the view's crowd instance and its voice blend, its cheers, falls and anticipation and the voices' bend (`ssx3_audio::crowd`, [sound.md](sound.md), *The crowd*), the enabled list, the impacts' info and `wtrig_play_info`); `ssx3_race::sound::impact_volume` the speed's curve; the contact reports its part (`ssx3_rider::object::Impact`); `ssx3-game`'s `audio/world_sound.rs` plays them: the view is the chase camera's eye, the instances' places the scripts' runtime's, the ambience banks loaded by name into bank 3 the tick after they're asked for, the 3D update against the chase camera. Left out ([deviations.md](../deviations.md), *Sound effects*): banks 8 and 9 (the location's kind-20 banks aren't extracted), the PA's line for id 77, synced infos (none on the disc), the shared queue's capacity, the two-player views.
- **WorldPainter:** parse kind 15; a 2D lookup per layer; the blend by rate (snap for rate ≥ 0, f² per query otherwise), defaults off the map, the snap after a respawn. Music, mix and ambience feed the audio; the rest feed the effects (fog, tint, sun, lighting, weather, sky, glows, camera, surface).

## Open questions

- ~~Banks 8 and 9; the crowd request's meaning; what `0x2A31F8` does for id 77.~~ The location's kind-20 banks, the last streamed in (*The trigger infos*); a request frame and the crowd instance's sources (*The crowd's sources*); the PA's rider line.
- Which location's kind-20 banks are loaded at a place follows the stream's load order (`0x3AA9B8`): a location's base page holds its blocks but its streamed textures and lightmaps, so its banks come in with its base page. Ported 2026-10-14 (`audio/world_sound.rs`, `load_location_banks`, by `ssx3_fx::stream::Cache`'s arrivals).
- What the audio does with the music pair, the mix and the ambience values (`0x28D6B0`, `0x2899C0`, `0x289720`), and the effects with theirs; the fields of Sun, Light glow, Lighting and Weather.
- The location index gp+0x788 is one for both players, and only view 0's rider sets it (`fx_view_step`, read again 2026-10-09): with two players, the second's queries ask the first's location.
- The defaults (`0x4D3518`–`0x4D3894`, and the constants at `0x49E784` the Fog constructor reads) are not matched to types.
- ~~Whether the octree's insert (`0x3289F0`) can place an entry below level 11, where the gather never looks.~~ It can't: the octree never goes below level 11 ([world.md](world.md)).
- The kind-13 header float (1.24) and the entries' two hashes are not read by any code seen.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2B7570` | `wtrig_update_view` | read | A view's tick: gather, then test each listed entry. |
| `0x2B72F8` | `wtrig_gather_view` | read | Re-gathers the view's entries when it moved > 10 cm. |
| `0x2B8120` | `wtrig_octree_gather` | read | The octree search with the 0.2-cell margin, to level 11. |
| `0x2BAAF8` | `wtrig_octree_gather_all` | read | A whole subtree's type-5 entries (unreachable). |
| `0x2B7630` | `wtrig_test_volumes` | read | The four volume tests and their weights. |
| `0x2B7FE0` | `wtrig_falloff` | read | The six falloff curves. |
| `0x2B5990` | `wtrig_touch_instance` | read | Finds or starts the record; weight, touched. |
| `0x2B58E8`, `0x2B58B8`, `0x2B4930` | `wtrig_find_instance`, `wtrig_alloc_instance`, `wtrig_instance_matches` | read | The record for (instance, volume, view); a free one; the match. |
| `0x2B4830`, `0x2B4870` | `wtrig_manager_create`, `wtrig_manager_destroy` | read | The global manager (gp+0x2264). |
| `0x2B55F8`, `0x2B56B0` | `wtrig_manager_new`, `wtrig_manager_delete` | read | Its constructor (40 records, the infos) and destructor (the file isn't freed). |
| `0x2B5740`, `0x2B5868` | `wtrig_load_infos`, `wtrig_free_infos` | read | `watrig.adl` into the info table; freeing it (no callers). |
| `0x2B4898`, `0x2B4908` | `wtrig_instance_init`, `wtrig_instance_delete` | read | A record's constructor and destructor. |
| `0x2B5AA0` | `wtrig_instances_update` | read | Each frame: release the untouched, play the touched. |
| `0x2B4960` | `wtrig_instance_play` | read | Starts a record's sound or follows its weight. |
| `0x2B5480`, `0x2B55C0` | `wtrig_instance_stop`, `wtrig_instance_clear` | read | Stops its sound (0.25) and clears it; clears it alone. |
| `0x2B60F8`, `0x2B5540` | `wtrig_info_get`, `wtrig_info_get_global` | read | An info's bank, slot and flag. |
| `0x2B6278` | `wtrig_info_special` | read | Type 4: id 77 calls `0x2A31F8`. |
| `0x2B5560`, `0x2B6640` | `wtrig_info_is_stream`, `wtrig_info_is_ambience` | read | Bank 5; type 3 (no callers). |
| `0x2B62D8`, `0x2B55A0`, `0x2B6350` | `wtrig_info_name`, `wtrig_info_name_global`, — | read | An ambience's name; type 4 has none. |
| `0x2B6358` | `wtrig_count_other_named` | read | Live records with a name and another id. |
| `0x2B6410` | `wtrig_volume_live_elsewhere` | read | The same instance and volume live in another record. |
| `0x2B6500`, `0x2B66B0` | `wtrig_info_gated`, `wtrig_info_synced` | read | Words 1 and 2 of an info. |
| `0x2B6530`, `0x2B6590` | `wtrig_instance_enabled`, `wtrig_enable_instance` | read | The enabled list (cached lookup; up to 200). |
| `0x2B66E0` | `wtrig_object_looped` | read | The instance object's time went back last frame. |
| `0x2B5B90`, `0x2B5C00` | `wtrig_stop_all`, `wtrig_stop_info` | read | Stops every record; those of one id. |
| `0x2B65F8`, `0x2B6628` | `wtrig_reset`, `wtrig_reset_enabled` | read | Stop all and empty the list; the list alone. |
| `0x2B6678` | `wtrig_set_enabled` | read | `+0x334`, or the audio's `0x289128`. |
| `0x2B6790` | `wtrig_keep_all` | read | Marks every live record touched. |
| `0x2B5C88` | `wtrig_play_info` | read | An impact: plays an info at a rider; enables gated instances. |
| `0x2B6468`, `0x2B7EB8` | `wtrig_instance_has_gated`, `wtrig_volume_ids` | read | Its first four volumes' ids; any gated. |
| `0x2B67C8`, `0x2B6808` | `wtrig_views_init`, `wtrig_views_delete` | read | The two view blocks. |
| `0x2B74E8` | `wtrig_views_forget` | read | Clears an entry from both views' lists. |
| `0x2B6830`, `0x2B6878`, `0x2B69B8` | `wtrig_block_load`, `wtrig_block_link`, `wtrig_block_insert` | read | A kind-13 block: links, back-links, inserts. |
| `0x2B6858`, `0x2B6948` | `wtrig_block_unload`, `wtrig_block_remove` | read | Takes its entries out. |
| `0x2B7040`, `0x2B7138` | `wtrig_insert`, `wtrig_remove` | read | An entry into or out of the octree (type 5). |
| `0x2B6A20`, `0x2B6C68` | `wtrig_bounds`, `wtrig_volume_bounds` | read | The entry's box; a volume's (the ellipsoid's signed). |
| `0x2B80E0` | `wtrig_identity_stub` | read | Returns its argument (no callers). |
| `0x2C0780`, `0x2C0130`, `0x2C03E8` | `wp_query_new`, `wp_query_init`, `wp_query_delete` | read | A query and its setting object; unlinking. |
| `0x2C04A0` | `wp_query_at` | read | The query (above). |
| `0x2C0738`, `0x2BACB8` | `wp_layer_record`, `wp_layer_find` | read | A layer's record under (x, y). |
| `0x2BB920` | — | read | Returns its argument (a stub). |
| `0x2C1F38`, `0x2C1F90` | — | read | A C string to 16-bit characters (each through `0x2C2060`), and back (`0x2C2158`). |
| `0x2C1A00`, `0x2C14E8` | `wp_quadtree_find`, `wp_quadtree_link` | read | The quadtree's lookup; its node pointers. |
| `0x2BAC30`, `0x2BB318`, `0x2BB298` | `wp_layer_link`, `wp_block_link`, `wp_block_attach` | read | A kind-15 block's offsets to pointers. |
| `0x2BB070`, `0x2BB2D0` | `wp_load_location`, `wp_block_detach` | read | From the stream's block loader and unloader. |
| `0x2BAEF8`, `0x2BAE68`, `0x2BB098`, `0x2BB0B8` | `wp_man_set_locations`, `wp_man_delete`, `wp_slot_init`, `wp_slot_delete` | read | The manager's slots. |
| `0x2BB200`, `0x2BB118`, `0x2BB040`, `0x2BAFE0` | `wp_file_open`, `wp_file_poll`, `wp_open_location_file`, `wp_poll_location_files` | read | The `.swp` loader (no callers). |
| `0x2C00D0`, `0x2C0110` | `wp_queries_restart_all`, `wp_queries_restart` | read | Every query's next answer snaps. |
| `0x2BACD8`, `0x2B8540` | `wp_static_init_types`, `wp_static_init_defaults` | read, skim | The type words; the defaults' tables (values not matched). |
| `0x2BC420`, `0x2BC4F0` | `wp_music_new`, `wp_fog_new` | read | Music (−1s); Fog (defaults from `0x49E784`). |
| `0x2BC450`–`0x2BC8F8` | `wp_mix_new` … `wp_danger_new` | skim | The other twelve constructors (vtables above). |
| `0x2BC928`, `0x2BCBD0`, `0x2BCC60`, `0x2BD010`, `0x2BD2D0`, `0x2BD690` | `wp_music_blend`, `wp_camera_blend`, `wp_fog_blend`, `wp_skybox_blend`, `wp_lighting_blend`, `wp_danger_blend` | read | The blends (f²). |
| `0x2BC9F0`–`0x2BD3C0` | `wp_mix_blend` … `wp_weather_blend` | skim | The other eight (value counts in the table). |
| `0x2BC4C8`, `0x2BD838`, `0x2BDE20`, `0x2C11E0` | `wp_camera_new`, —, —, — | read | The camera setting's constructor, equality, reset and value (*The camera setting*). |
| `0x2BC820`, `0x2BD3C0`, `0x2BDC08`, `0x2BDF80`, `0x2C1308`… | `wp_weather_new`, `wp_weather_blend`, —, —, — | read | The weather (type 12, vtable `0x4839C8`, 0xA0 bytes; slots `+0x214` blend, `+0x224` equality, `+0x22C` reset): nineteen values, each current at `+0x08` + 8k and its target after it, from the defaults (the distance −99999), blended as the fog's (the targets the record's), equal when all nineteen are, reset to the defaults with the distance 0; the getters (`+0x15C` + 8k) give the current values. Ported: `ssx3_fx::snow::WeatherQuery`. |
| `0x2BC5B8`, `0x2BCEE0`, `0x2BD9A0`, `0x2BDE98`, `0x2C1250`–`0x2C1278` | `wp_screentint_new`, `wp_screentint_blend`, —, —, — | read | The screen tint (type 7, vtable `0x4844E0`, slots `+0x214` blend, `+0x224` equality, `+0x22C` reset): six values from (1, 1, 1, 0, 0, 0) (the distance −99999, `0x49E7A0`), blended as the fog's (value = f² × the record's + (1 − f²) × value, the target the record's), equal when all six are, reset to the defaults with the distance 0 (none kept); the getters give the current values. Ported: `ssx3_fx::tint::TintQuery`. |
| `0x2BC638`, `0x2BD0A0`, `0x2BDA60`, `0x2BDED0`, `0x2C1288`–`0x2C12C8` | `wp_sun_new`, `wp_sun_blend`, —, —, — | read | The sun (type 9, vtable `0x484070`, 0x50 bytes; slots `+0x214` blend, `+0x224` equality, `+0x22C` reset): nine values from (0, 0, 1, 1, 1, 1, 0, 1, 1) (the distance −99999), blended as the fog's but value 6, an int, blended in floats and truncated; equal when all nine are; reset to the defaults with the distance 0; the getters give the current ones ([effects.md](effects.md), *The sun, glows and lens flares*). Ported: `ssx3_fx::lens::SunQuery`. |
| `0x2BD750`–`0x2BD7B8` | — | read | The 14 hooks: `jr ra`. |
| `0x2BD7C0`–`0x2BDDA0` | — | read (Music), skim | "Equals a record" (`+0x224`); Lighting's (`0x2BDB58`) compares its four entries with `0x2BAE28`. |
| `0x2BDDD8`–`0x2BDFF0` | — | read (Music), skim | Resets (`+0x22C`). |
| `0x2BE000`, `0x2BF068` | `wp_music_read`, `wp_music_write` | read | Music's state to and from a stream. |
| `0x2BE0A0`–`0x2BEFC8`, `0x2BF108`–`0x2C0030` | — | skim | The others' reads and writes. |
| `0x2BC228`–`0x2BC418`, `0x2C1180`–`0x2C13A8` | — | skim | Default methods (stubs). |
| `0x2BAC10`, `0x2BAE08`, `0x2C13B0`, `0x2BC208`, `0x2C0898`, `0x2BB960` | — | skim | Static initialisers. |
| `0x2BB3E0`, `0x2BB408`, `0x2BB650` | — | skim | The debug view of a layer. |
| `0x2BAE28`, `0x2BAE58` | — | skim | A colour compare; called from the stream (`0x3A61D8`). |
| `0x2C13D0`–`0x2C1EA0` | — | skim | The quadtree builder (no callers). |
| `0x2C0858` | — | skim | No callers. |
| `0x2B40B0`–`0x2B4818` | — | skim | The audio's tail (26). |
| `0x2B9060`–`0x2BAA20` | — | skim | Out-of-line sound request helpers (17, none called). |
| `0x2B8E28` | `debug_printf_stub` | read | An empty variadic function. |
| `0x2C21F8`, `0x2C2230`, `0x2C2268`, `0x2C22A8`, `0x2C22E0`, `0x2C23B0` | `wstr_len`, `wstr_copy`, `wstr_from_ascii`, `wstr_to_ascii`, `wstr_ncopy`, `wstr_cat` | read | UTF-16 strings. |
| `0x2C23F8`, `0x2C2440`, `0x2C24E8` | `wstr_sprintf`, `wstr_sprintf_ascii`, `wstr_sprintf_ascii2` | read | Wide `sprintf` (the last two identical). |
| `0x2C1FF0` | `memcard_ps2_create` | read | The memory card object (0x1500 bytes). |
| `0x2C2028`–`0x2C6B08` | — | skim | The memory card, threads, mutexes, buffers (about 120). |
| `0x2C7168`, `0x2C71A0` | `console_config_new`, `console_config_read` | read | The console's settings and clock. |
| `0x2C6BC0`–`0x2C70E8` | — | skim | Locale, time and date formatting. |
| `0x2C2C40`, `0x2C73E8` | — | skim | A float table builder; a tools-area callee. |
