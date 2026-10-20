# Loading: the world's streaming, the script data and the movies

What decides which parts of the world are in memory, how the disc is read, the NIS script files and the movies (PLAN.md Phase A, first pass, 2026-10-06). Areas: `streaming` (`0x3A4000`–`0x3B0000`), `movies` (`0x3B0000`–`0x3B4000`) and `data` (`0x270000`–`0x280118`; `0x280118`–`0x2848D0` was skimmed by the audio pass). Read: the World and its cache, the stream index `bam.sdb`, the locations' and pages' state machines, the camera views that stream pages in, the reader, the block memory, what each block kind does at load and unload, the world-script cache; the script engine's files, when they load and how a NIS is chosen; the boot movies and the movie stream's clock. Skimmed: the block kinds' link code, the NIS tracks and players, the replay's methods in this area, the MPEG decoder. Read for context outside these areas (not renamed): the GameModule's location requests (`0x22D8C8`, gameflow) and the front end's movie code (`femodule_tick`, the movie player at `0x252E70`–`0x253410`).

## What the player meets (summary for the port)

- **The world is 49 locations** (`bam.sdb`, below): the five peaks' hub locations, a shared one, the courses and their links, and five skies. A location's geometry, collision, scripts and settings come in **one page** (its *base page*, one chunk group of `bam.ssb`). Its textures and lightmaps come in **separate pages, streamed by distance from each player's camera**.
- **Which locations are loaded is decided by script, not by distance:** the race asks for an event's locations (gameflow's location requests, below; script native 68, [scripts.md](scripts.md)). Requests 43–48 stay loaded; the rest are unloaded when another event's set comes in. A request that blocks makes **the race wait** (the GameModule's `+0x1D0` = 0) and reads the disc at full speed.
- **Texture pages** within 1.5 × the far plane of a player's eye (the camera asks, [camera.md](camera.md)) are wanted each tick, the nearest first; a page not wanted for 6 ticks is dropped, 4 frames after the renderer is done with it. The camera knows how far around the eye everything is loaded (the *loaded radius*).
- **Reading is paced**: one 32 KB chunk every 60 / (rate / 32 KB) ticks; 250 KB/s with one view, 450 KB/s with two, 800 KB/s while a location loads, while the race waits, or when a flag of the request object (`+0x1C0`, not read) is clear.
- **NIS cinematics** (race intros, podiums, transports, Big Challenge intros: 167 scripts) are picked per situation from a filter file for the event, by the riders cast in each role, the lowest counter first (presumably the least played), at random among equals; the player may skip one (control 0x6F, Cross). The HUD is hidden while one plays. How they play: [nis.md](nis.md).
- **Movies:** at boot the EA logo, THX and the intro (or the DJ intro), only the intro skippable (controls 0x70, 0x7A); music pauses while a movie plays. Movies carry their own EA audio track (contrary to `docs/formats/ea-audio.md`, below); video is paced by the clock and nudged toward the audio.

## The World

`world_new` (`0x3A61D8`, from the GameModule's load) builds the World (0x18 bytes, tag `World`, kept at gp+0x16E0 and the GameModule's `+0x10`):

| Field | |
|---|---|
| `+0x00` | `cWorldCache` (0x1C00 bytes, `worldcache_new` `0x3A7920`) |
| `+0x04` | `cWScriptCache` (0x10 bytes, `0x3AC318`): the world-script blocks by location (below) |
| `+0x08` | `cWorldPainterMan` (8 bytes, `0x2BAE58`, [worldpainter.md](worldpainter.md)) |
| `+0x10`, `+0x14` | cleared |

It also calls `0x32D6D8(10, 4, 2, 5)` (the collision area; not read). **`world_open`** (`0x3A6630`, from gameflow's `0x22F6A0`) closes the cache (`0x3A7AE0`), opens it on the world's name and the octree (`worldcache_open`), then gives the script cache and the WorldPainter the location count (49). **`world_tick`** (`0x3A6478`, from `gamemodule_tick` twice, `0x22F6A0` and `0x244918`) is `worldcache_tick`. `world_reset_instance_flags` (`0x3A6350`; from gameflow's `0x2300E0` and `0x230170` and from `0x26D918`) gives every instance of every loaded location its default flags again (`+0x08` = the high half shifted down, | 2, as `scripts_block_link` does at load).

**The cache** (`cWorldCache`):

| Field | |
|---|---|
| `+0x000` | the stream index (`bam.sdb`, read whole) |
| `+0x004` | the shared block table (tag `SharedTable`): blocks of location 0xFF |
| `+0x008` | the per-location block tables (49 pointers, made when a location loads) |
| `+0x00C` | the memory manager (`WORLD MEMMAN`, 0x13C bytes, below) |
| `+0x010` | the zone manager (0x2E8 bytes): locations, views, the tree walk (below) |
| `+0x300` | the stream manager (`cStreamMan`, 0xE8 bytes, below) |
| `+0x3E8` | the block handler (`cPS2ChunkResolve`, below) |
| `+0x3EC` | the page count (159) |
| `+0x3F0` | the page slots, 0x18 bytes each (below) |
| `+0x1BF0` | how long an unwanted page lives: 60 × 0.1 (gp−0x23CC) = **6 ticks** |

`worldcache_tick` (`0x3A7DE0`): the zone manager's tick, then the pages' (`hullpage_tick`), then the reader's (`stream_man_tick`).

`worldcache_open` (`0x3A7B10`): the memory manager; `|<name>.sdb` read whole (`0x3E1418`), its location pointer patched; the shared block table from the index's counts; the per-location table array cleared; the block handler made and given the octree; the reader's file `|<name>.ssb`; the zone manager opened on the index; the page slots cleared (`worldcache_pages_init`). `worldcache_close` (`0x3A79E8`) unloads every page (`worldcache_pages_drop_all`, cancelling a read in progress), destroys the handler and the tables, closes every location still loaded and frees the index.

## The stream index (`bam.sdb`)

Its layout (the locations, the kd-tree's nodes, the pages and their chunk groups) is in [docs/formats/sdb.md](../formats/sdb.md).

## Locations and their states

The zone manager (cache `+0x10`; `zones_init` `0x3A8CD8`, `zones_open` `0x3A8B50`): `+0x00` the cache, `+0x04` the index, `+0x08` the locations, `+0x0C` the nodes, `+0x10` the pages; `+0x14` + 8·i the location's state and `+0x18` + 8·i the priority its base page is wanted at; `+0x220`, `+0x230` the world's bounds; `+0x240` + 0x50·k the two views (below); `+0x2E0`, `+0x2E4` counts of locations loaded and active, rebuilt each tick.

**A location's state** (`zones_tick`, `0x3A8DA8`, each tick):

| State | Meaning, and what the tick does |
|---|---|
| 0 | not loaded |
| 1 | asked for: its memory is opened (`worldcache_location_open`: a section allocator on the 16 KB pool for the five skies, on the 128 KB pool for the rest, and its block table), its base page wanted at its priority and pinned; → 2 |
| 2 | loading: when the base page is in, → 5, and the renderer is told (`gfx` vtable `+0x334` with the location) |
| 3 | asked to go: its base page released (`hullpage_release`, stale at once) and every leaf page of its tree too (`zones_release_pages`); → 4 |
| 4 | going: when the base page and all its leaves are free, → 0, its memory closed (`worldcache_location_close`) and every rider's references refreshed (`world_location_unloaded_refresh`: `0x2F56C0` and `0x122658` on each rider) |
| 5 | loaded: its leaf pages stream by the views too (`zones_view_refresh` walks 5 and 6), but count only in the loaded radius over all locations (`+0x288`) |
| 6 | loaded and **active**: its leaf pages count in the loaded radius the camera waits on (`+0x284`); and only an active location's instances and patches are drawn (the draw tests `0x229FB8`, `0x22A118`), each one only while the leaf page its bytes name is loaded ([render.md](render.md), *The instance draw test*) |

Then both views are refreshed (`zones_view_refresh`). The calls that move them: `zones_location_load` (`0x3A9418`, priority, location): 0 → 1, 3 → 5 (the unload cancelled), refused in 4; `zones_location_unload` (`0x3A94A8`): 1 → 0, 5 or 6 → 3, refused in 2; `zones_location_activate` (`0x3A9528`): 5 → 6, which also sets flag 0x40 in every patch of the location (`worldcache_location_mark_patches`: the patch block's u16 `+0x0A`). `zones_location_is_loaded` (5 or 6), `zones_location_is_unloaded` (0).

**Who asks: the GameModule's location requests** (gameflow, `0x22D8C8`, from the GameModule's tick; read 2026-10-09 with the request calls, [gameflow.md](gameflow.md), *Sections*). A table at `0x441D68` holds 49 requests of 16 bytes: the request's id, its location (−1 in the image, filled at run time; how is not read), its state and a priority class: requests 0–42 class 0, 43 class 1, 44–48 class 2, wanted at 0.9, 0.91 and 0.92 (`0x44BE08`): **above any view page (0.8 at most), so base pages always load first**. Request states: 0 idle, 1 loaded, 2 loaded and active, 3 to load, 4 to load and activate (blocking), 5 to unload, 6 loading, 7 unloading, 8 loading to activate (blocking). Each tick it walks the requests in use: 5 → `zones_location_unload` → 7; 7 → idle once unloaded; 6 → 1 once loaded (`0x230328`, a hook); 8 → 2 once loaded, and **activated** (`zones_location_activate`). Then, with nothing unloading, it starts every 3 (→ 6) and 4 (→ 8). The only other caller of `zones_location_activate` is `section_request_activate` (`0x22D468`) on a section already loaded (1 or 5 → 2). **So a race's locations are all active**: its load asks for every section of the event, its sky and `TRANSP` through `section_request_activate` (`section_load_event`, a blocking load each), and only `section_stream_event` (native 68's mode 0, the free ride's transport) asks without activating (`section_request_load`): a location it brings in stays 5, loaded but neither drawn nor waited for, until a later `section_load_event` activates it. The event tables at `0x442088` (0x28 bytes an event: id, a count, a hub request, request 43, up to six more) name each event's set; script native 68 asks for one ([scripts.md](scripts.md)).

**The read rate** follows from it (`stream_man_set_rate` with `0x441D50[mode]`): mode 2 (819,200 B/s) while a location loads; else mode 3 (819,200) when the request object's `+0x1C0` is clear (not read); else mode 1 (460,800) when both views are on (split screen) and mode 0 (256,000) with one. **Mode 4 (819,200) while a blocking request loads (or while the object's `+0x1B4` sequence, not read, is in its states 3–4): then `+0x1D0` is 0, which is what the race waits on** (main.md, *The GameModule's tick*, step 3).

## Pages (`cHullPage`)

A page slot (cache `+0x3F0` + 0x18·p):

| Field | |
|---|---|
| `+0x00` | the state: 0 free, 1 wanted, 2 loading, 3 loaded, 4 freeing |
| `+0x04` | pinned (a location's base page while it's loaded) |
| `+0x08` | the page's record (`cHullPage`, 0x10 bytes, `hullpage_new` `0x3A7728`: the index's page, its block count, the blocks received so far, their list: u8 kind, u8 location, u16 id each) |
| `+0x0C` | its priority |
| `+0x10` | the tick it was last wanted (the game manager's ticks run, `+0x1C`) |
| `+0x14` | the renderer's frame when it went to 4 |

`hullpage_want` (`0x3A7F98`, priority, page): the tick and the priority stored, unpinned; 0 → 1, 4 → 3 (kept). `hullpage_pin` sets `+0x04`; `hullpage_release` unpins and backdates the tick so the page is stale at once.

**`hullpage_tick`** (`0x3A81B8`). A page is *stale* when unpinned and not wanted for 6 ticks or more. For each slot: 1 and stale → 0; 1 otherwise is a candidate, the highest priority winning (strictly greater, so of equals the lowest slot); 3 and stale → 4, noting the renderer's frame (`gfx` `+0x394`); 4 → unloaded (`hullpage_unload`: each block released, newest first, then the record freed) **once more than 4 frames have been drawn since**, → 0. Then, **if the reader is idle, the best candidate starts loading**: its record made, the reader asked for the page's block count from the page's offset (`stream_man_request`), → 2. **One page loads at a time**; it becomes 3 when the reader has its last block (`hullpage_set_loaded`). `hullpage_flush_unwanted` (`0x3A83F8`; from the GameModule's tick as a wait for the views starts, below, and from `0x3A8518`, which nothing calls) drops every page not wanted this tick (unpinned, last wanted before this tick) without the wait: a wanted page freed, a loaded one unloaded at once, a freeing one unloaded whatever its frames.

## The views: textures by distance

Two views (zone manager `+0x240` + 0x50·k), one per player:

| Field | |
|---|---|
| `+0x240` | on: set by the camera's prefetch (`cam_stream_prefetch`, [camera.md](camera.md)) for each player's view |
| `+0x244`, `+0x248` | moved since the last walk; the tick of the last walk |
| `+0x250` | the centre (the eye) |
| `+0x260`, `+0x270` | the box: centre ∓ the radius |
| `+0x280` | the radius (≥ 0) |
| `+0x284` | **the loaded radius** over the active locations |
| `+0x288` | the same over all loaded locations |

`zones_view_set` (`0x3A91A8`, radius, manager, view, centre) is how the camera asks (`cam_stream_prefetch`: the eye and 1.5 × the far plane, [camera.md](camera.md)): the centre (the eye's four words, so the box's w is the eye's, taken as 1 by the port), the radius (no less than 0), the box centre ∓ the radius in x, y and z, the moved flag set and both loaded radii and the walk's tick cleared. `zones_view_refresh` (`0x3A98B0`, each tick for both views, and from the two radius queries): both loaded radii start at the radius; for each loaded location (5 or 6) the tree is walked from its root (`zones_view_walk`, `0x3A9B78`):
- a node whose box misses the view's box is skipped with its children;
- a leaf with a page: its distance from the eye (`zones_box_distance`, `0x3A99A0`: −1 inside (each axis tested inclusively), else the distance to the box: one axis's gap as it is, two or three through the root of their squares' sum). Inside: priority 0.8 (gp−0x23C8), and if the page isn't loaded the loaded radius drops to 0. Outside but beyond the radius: skipped with its children. Within: priority (1 − distance / radius) × 0.8 (gp−0x23C4), and if the page isn't loaded the loaded radius drops to that distance. For an active location the result goes into `+0x284`; the least over all goes into `+0x288`. **The page is wanted** at that priority;
- child a is visited when the view box's min is on its side of plane a, child b when the box's max is on its side of plane b (VU0: the four-component product, so the plane's d times the box's w).

The page wanted is the leaf page record's own index (u16 `+0x02`). A leaf beyond the radius returns before its children; inside or within, the loaded radius taken is the active one (`+0x284`) even for a location only loaded, then stored back only for an active one, and the least goes into `+0x288`.

`zones_view_radius` (`0x3A9230`) and `zones_view_radius_all` (`0x3A92C0`) refresh the view, then give the centre and the loaded radius less 0.5 (true when positive; false with the view off): the camera's prefetch reads the first.

**The race waits for the views** (the GameModule's tick, `0x2306A8`, and its draw, `0x22AFF8`; read 2026-10-09). Each drawn frame the draw calls `gameviews_stream_prefetch` (`0x22E8A8`: `cam_stream_prefetch` for each player camera, which sets the view and its *streamed in* flag `+0xB4`), then, when no wait is under way (GameModule `+0x9C` clear) and `gameviews_streamed_in` (`0x22E910`: every camera's `+0xB4`) is false, starts one (`+0xA0` and `+0x9C` set); the stream pause object (`GenericStreamPause`, GameModule `+0x98`, vtable `+0x14`: `0x2442C8`, read 2026-10-14, hands its argument back, [saves-2.md](saves-2.md)) is then told whether the frame is streamed in, and its answer, that same flag, decides whether the rest of the frame is drawn: a frame whose views aren't streamed in draws nothing (read 2026-10-14 in the words: the pause's answer 0 branches at `0x22B0D4` to the draw's end, `0x22C01C`, past the mode's fade `0x22B0DC`, the views' 2D `0x22B0FC`, the world, the UI `0x22BFB8`, `gfx_end_frame` through the graphics vtable `+0xA4` at `0x22BFE8`, `audio_tick` `0x22C004` and `wtrig_instances_update` `0x22C00C`). With no `gfx_end_frame` no frame is built, so the render thread neither sends nor swaps (`gfx_frame_swap` `0x382630`, which clears the next buffer to the background colour, comes only with a frame): **the screen keeps the last frame drawn**, the HUD's too, and the audio frame's steps wait with it (ported 2026-10-14: `ssx3-game`'s `render/present.rs`, `Hold`, the frame drawn into an image and shown while the cameras draw into a spare). Each tick, the GameModule's tick first asks `gameviews_streamed_in` and the sections' `+0x1D0`: with both, the reader is **paced** (cache `+0x3D4`, the reader's `+0xD4`, = 1), `+0x9C` and `+0xA0` are cleared, the world ticks (`world_tick`), then the sections (`section_tick`), then the game. Otherwise **the race is held**: the reader is unpaced (taking every chunk the drive has ready each tick), the world ticks, the views' update (`0x22E830`, each camera's view `+0x1C`), and only while a blocking load runs the state step and `section_tick`; on the wait's first tick (`+0x9C` was clear and the views still aren't in) the prefetch runs again and `hullpage_flush_unwanted` drops every page not wanted this tick; then the tick returns without the game's. Nothing of the race moves while held. **The race's first tick is held**: the cameras come from the load not streamed in (`cam_object_new` `0x15DCE0` clears `+0xB4`) and the game manager draws only after a tick, so the first tick finds no view in, updates the views and prefetches around them; the race's own tick starts on the second (ported 2026-10-21: `crate::ride::make_cameras` before `world/stream.rs`'s tick).

**Ported** (2026-10-09): the locations' states, the page slots, the views and their walk, the reader's pace, the section requests and tick, and the wait, in [ssx3_fx::stream](../../crates/ssx3-fx/src/stream.rs); `ssx3-game`'s `world/stream.rs` drives it from the race camera each tick and applies the draw test. Not modelled: what a page's blocks do (only its chunk count from `bam.ssb` is kept), the block memory (taken to have room always), the drive's latency and its speed unpaced (the whole page in one tick), `GenericStreamPause`'s picture ([deviations.md](../deviations.md), *Streaming*). Run down Snow Jam's race line at 25 m/s (`crates/ssx3-fx/tests/stream_retail.rs`), the race is never held, and a leaf page of an active location within the far plane is missing on 119 of 28,568 ticks, never nearer than 238 m: what a racer sees of the page streaming is pop-in far off; what the zone states change is that only the event's locations are drawn. `zones_box_loaded` (`0x3A9610`, no caller found) tells whether location 0's base page and every leaf page of an active location touching a box are in.

## The reader (`cStreamMan`)

Built inside the cache (`stream_man_new`, `0x3A68A0`):

| Field | |
|---|---|
| `+0x00` | the cache |
| `+0x04` | the file name: a bar, the world's name and `.ssb` (`stream_man_set_file`) |
| `+0x84`, `+0x88` | the CD buffer (min(512 KB, 0x68000 + `0x3E0200(2, 1, 1)`), tag `cStreamMan CDBUFFER`) and EA's async reader on it (`0x3E0228`) |
| `+0x8C` | the decompression buffer, 80 KB (`cStreamMan DECOMPRESS`) |
| `+0x90`, `+0x94`, `+0x98` | busy; the page being read (−1 none); its blocks still to come |
| `+0x9C` | the read's handle |
| `+0xA0`, `+0xA4` | a block header split across two chunks: its bytes so far, up to 8 |
| `+0xAC` | a block is waiting for memory |
| `+0xB0`, `+0xB4` | the decompressed bytes left in this chunk, the cursor |
| `+0xB8`, `+0xBC`, `+0xC0` | the current block: kind, location and id (u8, u24), bytes still to copy |
| `+0xC4`, `+0xC8`, `+0xCC`, `+0xD0` | an empty block; copying; its memory; the write cursor |
| `+0xD4` | paced (1 by default) |
| `+0xD8`, `+0xDC` | the rate (B/s, at least 32 KB/s; 100 KB/s at reset); ticks per chunk = the tick rate / (rate / 32 KB) |
| `+0xE0`, `+0xE4` | the countdown to the next chunk, in timer ticks; the tick last seen |

`stream_man_request` (`0x3A6AD8`, page, blocks, offset): refused while busy; else EA's reader opens a chunked read from the offset **that stops at the chunk tagged `CEND`** (`0x3E07D8` with `0x444E4543`), and the countdown is cleared. `stream_man_cancel` (`0x3A6B60`) ends it.

**`stream_man_tick`** (`0x3A6BE8`), while busy: first a block left waiting for memory is retried; then, when paced, the countdown loses the timer ticks since last time (the game manager's `+0x18`) and the tick returns while it's above 0. **Each chunk** the reader has ready (`0x3E0E30`): the countdown is reset to the ticks per chunk, the chunk's payload (after its 8-byte header: tag, u32 size) is RefPack-decompressed into the 80 KB buffer (`stream_man_decompress` → `0x3B4348`), the chunk handed back, and the blocks parsed (`stream_man_parse_blocks`); a paced read stops after one chunk. When the reader has no chunk and says the read is over (`0x3E1080`), the page is marked loaded and the reader goes idle.

**`stream_man_parse_blocks`** (`0x3A6D88`): reads each 8-byte block header (u8 kind, u24 size, u8 location, u24 id: [world.md](../formats/world.md) §2), keeping a header cut by the chunk's end for the next, and asks the cache where the block goes (`worldcache_block_alloc`): −1 means no memory yet (stop; retried next tick), 0 means skip its bytes (a block already in memory, or empty), else the payload is copied there across as many chunks as it takes; when the last byte is in, the cache is told (`worldcache_block_done`). An empty new block is reported with a dummy address (gp+0x16F8). When the page's block count reaches 0, the rest of the chunk is dropped.

## Block memory

**The block tables** (`blocktable_new`, `0x3A77D8`, 0xE8 bytes; one shared, one per loaded location): `+0x00` the entries, `+0x04` + 8·k kind k's entries and `+0x08` + 8·k their count, sized by 28 i16 counts (the index's or the location's). **An entry is a u32: a reference count in the low byte, the block's address / 4 in the upper 24 bits.**

**`worldcache_block_alloc`** (`0x3A85E0`, page, kind, location | id << 8, size): the entry's count goes up. If it was already in use, the block is a repeat: it's added to the page's list (so the page holds a reference) and skipped. Else, by kind, from the location's section allocator: kinds 1, 2, 3, 11, 12 (patches, models, instances, vis curtains, collision) aligned to 16, kinds 9 and 10 (textures, lightmaps) to 128, the rest to 4; shared blocks (location 0xFF) from the main heap (`BxStream SHAREDMEM`); **kind 14 (AI paths) always from the main heap** (`BxStream AIPATH`). With no memory the count goes back down and −1 makes the reader wait.

**`worldcache_block_done`** (`0x3A8820`): the block added to the page's list, then handed to the block handler's load (`+0x1C`), whose result (the address, or 0) goes into the entry. **`worldcache_block_release`** (`0x3A8970`): the count goes down; at 0 the entry keeps only its count and the handler's unload (`+0x24`) runs; a shared block it says to free is freed.

**The memory manager** (`worldmem_new`, `0x3A7570`, tag `WORLD MEMMAN`): three pools of fixed blocks from the table at `0x44BDE0` (type, count, size): **2 × 16 KB, 0 × 32 KB and 53 × 128 KB** (6.6 MB for all locations' own blocks), each block a record of 0x18 bytes (memory, size, used, padding, in use, next free); 64 slots for per-location section allocators. A section allocator (`worldmem_location_open` `0x3A7668`; `worldmem_section_alloc` `0x3A73C8`) bump-allocates in its current block, then tries its other blocks, then takes a new block from its pool.

## The block handler (`cPS2ChunkResolve`)

`chunkresolve_new` (`0x3AA8E8`, 0x14 bytes, vtable `0x494A00`; its base `0x494AC0` is abstract): `+0x00` the World, `+0x0C` the octree, `+0x10` **the lightmaps' texture-id base = the shared texture count (788)** (set by its init `0x3AA990` from the index's `+0x2A`). A reference in a block is a u32 *location | id << 8*; resolving it takes the location's table, the kind's entries and the entry's address (0 when not loaded); the methods `+0x2C` … `+0xB4` do this for each kind's references in place.

**At load** (`chunkresolve_block_loaded`, `0x3AA9B8`, a switch on the kind, table `0x494920`):

| Kind | What happens |
|---|---|
| 0 materials | `+0x4C` (`0x3AA2A8`): `+0x10` −1 → 0, else a pointer to `+0x14` |
| 1 patches | the patch's lightmap index (u16 `+0x1A2`) += 788; into the octree (type 1) by its box (`+0x158`–`+0x16C`) |
| 2 models | `+0x2C` (`0x3AB990`): material references, object tables |
| 3 instances | `+0x6C` (`0x3ABDF8`), then into the octree (type 0) by its box (`+0x60`–`+0x74`) |
| 4 particle models | `+0x74` (`0x3AA118`) |
| 5 particle instances | `+0x8C` (`0x3AA250`: its model reference `+0x64` resolved); `+0x08` = 7; octree type 2 by `+0x68`–`+0x7C` |
| 6 lighting | `+0xAC` (`0x3AA7A0`, read: refuses a light whose `+0x0C` has 0x100 and any kind but 1 (spot) and 2 (point); holds an accepted one's range `+0x1C` to 5000); accepted, `+0x08` = 6 and octree type 2 by `+0x44`–`+0x58` (so no directional or ambient light is in the octree; [effects.md](effects.md), *The near set's lights*) |
| 7 halos | `+0xA4` (`0x3AA728`); `+0x08` = 8; octree type 2 by `+0x28`–`+0x3C` |
| 8 splines | `+0x94` (`0x3AA4B0`); each segment (count `+0x20`, list `+0x24`, next `+0x64`): `+0x08` = 1, octree type 2 by `+0x6C`–`+0x80` |
| 9 textures | registered with the renderer (`gfx` vtable `+0x174`) under its id |
| 10 lightmaps | the same under id + 788 |
| 11 vis curtains | the GameModule's `+0x8C` object (`0x242418`) |
| 12 collision | `+0x9C` (`0x3AA558`) |
| 13 sound triggers | `wtrig_block_load` with the audio system's `+0x4C` ([worldpainter.md](worldpainter.md)) |
| 14 AI paths | `0x12A340` on the riders' manager (the GameModule's `+0x0C`); freed at once if refused |
| 15 WorldPainter | `wp_load_location` |
| 16 scripts | `wscache_attach_block`, then `0x230420` on the GameModule with the location |
| 17 camera triggers | `cam_triggers_on_world_load` |
| 18 NIS table | `scriptengine_nis_block_attach` (below) |
| 19 | the back end (`be_interface(…, 10)` → `0x154848` with the block's first word and the rest); no kind-19 block on the disc |
| 20 audio banks | `0x2869D0` on the audio system |
| 21 radar | `0x210618` |
| 22 slides | `slides_set_data` ([world.md](../formats/world.md) §2) |

**At unload** (`chunkresolve_block_unloaded`, `0x3AAFE8`, table `0x494980`): kinds 1, 3, 5, 6, 7, 8 leave the octree (`0x3289F0`, `0x327F80`); 9 and 10 are released by the renderer (`gfx` `+0x194`); 11 `0x242448`, 13 `0x2B6858`, 14 `0x12A490`, 15 `0x2BB2D0`, 17 `0x16CF88`, 18 `scriptengine_nis_block_detach`, 19 `0x154850`, 20 `0x286A40`, 21 `0x210650`, 22 `0x2D9868`; kinds 0, 2, 4, 12 and 16 need nothing. Ported for the riding by location (2026-10-15: `ssx3_rider::collide::CollisionWorld::set_location`, from `ssx3-game`'s `world/stream.rs`: the patches, instances and spline segments filed and the roots grown at a location's load, every query leaving them at its unload with each removal counted; a location's blocks all come in its base page).

## The world-script cache (`cWScriptCache`)

`+0x04` an array of location slots (0xC bytes: u16 the state, 0 none, 1 loading, 2 loaded; u16 1 when the stream owns the memory; `+0x04` a file handle; `+0x08` the block), `+0x08` their count (`wscache_set_locations`, `0x3AC350`). A kind-16 block arrives through `wscache_attach_block` → `wscript_location_attach` (`0x3AC7A0`: state 2, owned, `scripts_block_link`, [scripts.md](scripts.md)). A loader for separate files (`|<name>.ssf`, tag `WScriptFile`, RefPack or raw: `wscript_file_open` `0x3AC708`, `wscript_file_poll` `0x3AC620`, the poll-all `0x3AC4D0`) has no callers, like the WorldPainter's `.swp` loader; the disc has no `.ssf` file.

## The script engine (NIS cinematics)

`ScriptEngine` (0xA50 bytes, gp−0x84C, also gp+0x3D8; `scriptengine_new` `0x277C48`, then `scriptengine_init` `0x277F38`, from `0x228318` at the game's start). It runs the in-game cinematics ("NIS") and the idle scripts; its embedded objects: the script handler (vtable `0x481A70` at `+0x2AC`: a sequence's start and end, and the binding of its objects to the game's, `0x2827A8`; [nis.md](nis.md); a first pass took it for a sound interface), the data sources (`+0x51C`, vtable `0x481AD8` at `+0x528`), the main vtable `0x481B28` at `+0x2A8` (`+0x0C` destroy `0x277DE0`, `+0x14` `scriptengine_object_add`, `+0x1C` `scriptengine_object_remove`, `+0x24` `0x279B78`, `+0x2C` **`scriptengine_tick`**, `+0x34` `0x2787F8`), the anim banks (`+0xA28`, `tScriptAnimBankInfo`), the sound banks (`+0xA38`, `tScriptSoundBankInfo`), two per-player blocks of 0x120 at `+0x6D0`.

### The files (`DATA/SCRIPTS/SCDAT.BIG`)

Which files exist, when each loads, the filter file and the `.isb` header: [docs/formats/nis.md](../formats/nis.md).

Every file in a BIG goes to `scriptengine_file_loaded` (`0x2795E8`) by its name's first three letters: `scr` a script (`.isb`, `0x27BDA0`, registered by `0x281E78`), `anm` an anim bank (`.afl`, `scriptanim_bank_add` `0x275228`: into the anim database's bank table at gp+0xD20, with the list of its non-empty clips; [rider.md](../formats/rider.md) §6 for the format), `snd` a sound bank (`0x2832A8`). The data slots (`+0x628` + 0x10·i, ten): the data source, its id, the async handle, owned. `scriptengine_poll_loads` (`0x278640`, from `gamemodule_tick` — **not an input recorder**, as main.md has it) attaches each finished file.

**The choice** (`nis_choose`, `0x27ADE8`, situation): the current cast is 21 words (`nis_cast_masks`, `0x27BAE0`): each is 1 << the character's index (`0x123128` on the rider; ten characters, the table `0x481520`) for the rider in that role, or 0: roles 0–2 three riders given by the caller, 3–4 the players (riders' manager `+0x40`), 5–9 the AI (`+0x48`), 10–14 others (`+0x5C`), 15–20 all riders (`+0x28`). A record qualifies when each of its nonzero masks shares a bit with its role's word. Among those with the **lowest play count**, one is taken at random (`rand` `0x317518`). So a podium script made for Zoe in role 0 plays only when Zoe won.

**Kind-18 blocks** (the NIS table, one per location): `scriptengine_nis_block_attach` (`0x278738`) stores the block at `+0x558` + 4 × `0x22E0D0(race, location)` (the section the location is loaded in); detach clears it. 18 words, the marks the cinematics' cameras are set by (`nis_mark_frame`, [nis.md](nis.md); [world.md](../formats/world.md) §2).

**`scriptengine_race_setup`** (`0x278080`, from the GameModule's load): the setup records (`SetupInfoHeap`, ten of 0x14 bytes on a free list), slot 0 loaded with `scdat_main.big`, the per-player blocks reset, two NIS players (`NISLists`, 0xCC bytes each, `+0x54C`) and two idle players (`IdleLists`, `+0x624`, each with its index).

**`scriptengine_tick`** (`0x278448`): the four players' ticks (`0x2769F0`), the sound and setup records' (`0x281DD8`, `0x2837C8`, `0x280E28` per player, `0x280368`). When a NIS plays (`+0x550` its player, 2 none) and may be skipped (`0x276D88`), **a player's press of control 0x6F skips it** (`0x276C70`) unless the debounce `+0x554` runs. While a NIS plays and the `hud` screen is on the UI stack, the HUD object (the GameModule's `+0x94`) gets `0x1F3708` or `0x1F3720` (presumably hide and show) as the player's `0x276FC0` says; a player state other than 3 (`0x2768C0`) also runs `nis_stop` (`0x27BCB8`). While a NIS plays, gp+0xA84 is set (`nis_play`, below), which moves the WorldPainter's location ([effects.md](effects.md), `fx_view_step`). The players, their queues, the sequences and the objects that bind to them, the cameras, the director and the cue lists: [nis.md](nis.md) (read 2026-10-09).

## The replay (what lies in this area)

Read in full 2026-10-11 and ported: [replays.md](replays.md), which supersedes this section and the table's replay rows.

The Replay object is built by the GameModule's load (`0x26ECE0`, the paths-input area, not read here); its methods run on into this area. Fields seen: `+0x00` the state (8 after loading a saved replay), `+0x3CC` the last tick, `+0x3D0` a key frame stepped over (the list's head?), `+0x484` the tick, `+0x488` the current key frame, `+0x48C` two per-player channels, `+0x61C` looping, `+0x63C` and `+0x640` the save buffers (`WriteBlock` 16 KB, `WriteTmp` 50 KB: `replay_alloc_write_buffers` `0x270C48`).
- `replay_step` (`0x270118`, seek): with seek, the key frame for the tick is found (`0x26E170`), the tick set to its own, both channels moved there (`0x26D200`) and `0x26D8B0` run with the key frame. Without, the tick advances; at the end it stops (state 3) or, looping, starts again from the top and restores the camera (`cam_ctrl_replay_restore`).
- `replay_race_end` (`0x270418`, from `race_leave` and the results screens): `0x26F6A8` when looping, then state 0xD.
- `replay_load_saved` (`0x271480`, from the GameModule's load): only when the saved rider count matches the race's: the saved settings copied, each saved frame rebuilt (`0x26FE58`, `0x26D3A0`) and each rider's channel set; state 8.
- Rider hooks `0x270508`–`0x2707D8` are called from the riding code (`0x114298`, `0x10E910`, `0x12CA30`, `0x116120`, `0x10E5D8`; and native 85 `0x304860`): the events a replay records. Not read.

## Movies

**Which movie when.** The front end plays them from its tick (`femodule_tick`, `0x1A27D8`): a mask at gp−0x1724 starts at 7, bit 0 the EA logo (`data\movies\eabig.mpc`), bit 1 THX (`thx.mpc`), bit 2 the intro (`intro.mpc`, or `intro_dj.mpc` when bits 22–24 of the options word at `0x535010`, the language, are 0 and `0x289B08` on the sound object says so: it returns its `+0x6C88` and clears it, a word the sound object's set-up (`0x284990`) makes 1, so **the first intro after boot in that language is the DJ's** and every later one, the title's attract loop's, the plain one; the intro also calls the back end's interface 4 first, not followed). Every boot movie is opened with no separate audio file (the player's parameters' second word: gp−0x1710 and gp−0x170C, both `""` in the image), so the audio comes interleaved. With no movie object, the lowest bit set is played: a `MoviePlayer` (0x44 bytes, `0x252D90`) is made, **the music paused** (`music_pause`), the movie opened (`movie_player_open`) and started (`movie_player_play`), and the bit cleared. While it runs the front end's own tick doesn't. **Only the intro can be skipped: a press of control 0x70 or 0x7A** on either of the two input maps at `+0xB0`, `+0xB4` of the object at gp−0x848 (`0x320710`); the EA logo and THX play to their end. Then the player is destroyed, the front end's `+0xB5ADC` set (its tick returns at once while it's set; what clears it isn't read) and, once no bit is left, the music resumes. Elsewhere: three EA trailers (`nfsxsell`, `nflxsell`, `st3xsell`) from the bonus material (`fe_bonus_event`, `0x195638`, table `0x440D28`; [frontend.md](frontend.md), *Bonus material*), and `ABC1`, `DBC2`, `EBC3`, the back country's movies (below).

**The back country's movies** (read 2026-10-11): records of 0x1C bytes (the path, 1, 1, 2.0, 0x21, 0, −1), one per NIS situation, in two tables: `0x481D4C` for the anamorphic screen mode (the options word's bits 20–21 at 2) and `0x481DEC` otherwise (`nis_movie_record`, `0x277B10`: the table + situation × 0x1C). Situations 0x1D, 0x1E and 0x1F are `ABC1.mpc`, `DBC2.mpc`, `EBC3.mpc` in the first (`0x482078`…) and `ABC1ws.mpc`… in the second (`0x482118`…): the anamorphic cut for the anamorphic mode, the `ws` cut (presumably letterboxed in the 4:3 frame) for 4:3 and 16:9. **Their user**: World Circuit's start sequence (`gamestate_start_side_begin`, `0x234E18`): for the section's event loaded (`+0x1BC`) 14, 15 or 16 (each peak's back country) when `player_event_new` says the player never started it, `+0x14` = 1; its tick's phase 0 (`gamestate_start_side_tick`, `0x234F58`) then queues on channel 1 (`nis_queue_plain`, `0x278B48` → `0x275B00`, flags 3) situation 0x1D for event 14 (and `music_start_side`, `music_pause`, then situations 0 and 1), 0x1E for 15, 0x1F for 16 (then 0x10 and 0x11), and readies channel 1. An entry from 0x1D is a movie (`nis_entry_is_movie`, `0x277B00`): `nis_player_find` opens it on the script engine's video player (`+0x500`, `nis_video_open`, `0x283610`: a `MoviePlayer`, the record's path, no separate audio), and `nis_player_start` plays it (`nis_video_play`, `0x2836D0`: `movie_player_play`, the cinematic's transition off, **the screen mode kept and set to 0** while it plays, every voice paused); `nis_video_close` (`0x283540`) destroys it, the voices resumed and the screen mode put back. Ported 2026-10-11: the NIS player's movie entries in `ssx3_race::nis`, played by `ssx3-game`'s `nis.rs` (`movie_tick`) through `crate::movie` ([nis.md](nis.md), *Movie entries*). `MTNALIVE.MPC` is on the disc but its name is nowhere in the executable.

**The player** (`movie_player_open`, `0x252E70`, params: the video file, an audio file, two flags): with no separate audio file (the boot movies' is "") one AV stream with a 512 KB buffer (`0x3AD910`), else a 384 KB video and a 128 KB audio stream (`0x3AD958`). `movie_player_begin` (`0x253090`) takes the first frame (`av_stream_start` with a 40 ms lead: `av_codec_decode_to(0)` decodes it, but the stream's count `+0x44`, zeroed by `av_stream_init`, stays 0 until `av_stream_next_frame` copies the codec's; read 2026-10-14), starts the audio, makes the video texture (`VIDTEX`, `0x253E40`) and scales it to the screen (the screen's size over the frame's, frame header `+0x04`, `+0x06`). `movie_player_tick` (`0x253410`; re-read 2026-10-11): unless a frame waits for the draw (`+0x40`), when one is due the frame taken (`+0x0C`) is uploaded to the video texture (its vtable's `+0x34`), the next taken (`av_stream_next_frame`) and `+0x40` set, which the draw (`movie_player_draw`, `0x253368`) clears as it shows the frame (the texture's `+0x24`; its `+0x2C` draws the last again); when no frame is left (`+0x0C` 0) and the player's `+0x00` is still 0, `+0x00` takes the stream's end status (`av_stream_status`), which ends it.

**The AV stream** (`av_stream_init`, `0x3ADA18`, 0x78 bytes): EA's chunked reader with two filters: chunks whose tag starts with `M` (`MPCh`, the video) and chunks of type `SC` (`SCHl`, `SCCl`, `SCDl`, `SCEl`: EA audio), the audio filtered out when there's no audio decoder (`0x3B4F90`). The file is opened by name, from a handle, or from memory (`+0x18` 0, 1, 2). **Every movie but `ABC1`, `DBC2`, `EBC3` and their widescreen copies interleaves `SCHl`…`SCEl` audio with the video**, the intros' with six channels ([movie.md](../formats/movie.md); counted on the files).

**Its clock** (`av_stream_clock_ms`, `0x3AE4F0`; re-read 2026-10-11, ported in `ssx3-game`'s `ui/movie.rs`): the EE timer in milliseconds less the start (`+0x4C`); with audio (`+0x54`), the audio's played position less the driver's latency (`0x3B5AB0`: 0, its `0x3C4D30` returning 0), and only when that has moved past the last one taken (`+0x50`, then kept): the drift `+0x58` = d − d/8 + (the position − the clock) (signed, truncated), and when |d| passes 0x108 the drift is reset to 0, the start moved back by d/8, and the clock taken again. `av_stream_frame_due` (`0x3AE2D0`): the position (clock + the lead `+0x40`) × 0.001 × the codec's frame rate (`0x3B0110`: the codec at `+0x14` asked through its vtable's `+0x2C`, not followed; the sequence header gives 25, and 29.97 for `EABIG`, whose audio that fits) into `+0x48`; due when the frames taken (`+0x44`) + 1 reach it. `av_stream_frame_due` (`0x3AE2D0`): the frame position = (clock + lead) / 1000 × the stream's frame rate; a frame is due when the frames shown + 1 reach it.

**The decoder** (`movies` area): EA's RCMP MPEG-2 decoder (a codec made lazily through a factory, `0x3B0150`; `RCMP::mpegbuff`, `RCMP::chunkbuff`; the MPEG-2 headers' parsers), and a `SHP` image path (`SHP%dx%dx%d`, `unShp`, `undxt`). Skimmed by its strings; the port decodes the MPEG-2 with the pure-Rust `na_mpeg2_decoder` (`docs/deviations.md`, *Movies*).

**The reward galleries' videos** (`cFEStateVideoPlayer`, [frontend-online.md](frontend-online.md), *The movie player*): `fe_gallery_view` (`0x1D0440`) on a video (kind 6) makes the player state with the record's file and no audio file (`fe_movie_set_file(…, 0)`); `fe_movie_new` (`0x1D2338`) sets `+0x270`, the skip allowed, to 1 for every movie, so Cross or Triangle (`fe_movie_input`, `0x1D2560`: the input's vtable `+0x2C` and `+0x34`) asks to stop (`+0x27C`), which `fe_movie_update` (`0x1D24F0`) honours unless `+0x278`; `fe_movie_finish` (`0x1D2680`) resumes the music and closes the state.

## Corrections to other files

- main.md: the GameModule's tick's `0x278640` is the script engine's file poll, not an input recorder.
- `docs/formats/ea-audio.md`: three movies have an audio track (above).
- `docs/formats/world.md` §1: `bam.sdb` is the stream index laid out above; kind 19 is the back end's (no block on the disc).

## Open questions

- How a location request finds its location (the table's −1 entries), and what the request object's `+0x1C0` and `+0x1B4` states are (gameflow).
- Whether split screen gets two views (each player camera's view slot `+0xB0`; the prefetch turns its view on).
- The NIS players, the `.isb` tracks' contents and the kind-18 block: read in [nis.md](nis.md).
- The renderer's handling of a texture page arriving after the geometry (`gfx` `+0x174`). (Patch flag 0x40 is the environment pass's blend by the frame's alpha, [render.md](render.md), *Terrain: the extra passes*; its texture `+0x1A4` is left as it is here, a world texture's id, which is its renderer id: textures register under their own ids.)
- `0x3A6330`, `0x3A8518`, `zones_box_loaded`: their callers.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x26EF50`, `0x26F4E0`, `0x26F778`, `0x26F1C8`, `0x2F7908` | `replay_reset`, `replay_restart`, `replay_finish`, `replay_set_state`, `replay_recording` | read | State 10 with the finish request `+0x60C`, `+0x608` and the rest cleared (nothing in states 14 and 15); 10 to 11; the finish request set (not in 14, 15); the state set; state 0 ([render.md](render.md), *Lightning*). |
| `0x26F1D0` | `replay_tick` | read | ([replays.md](replays.md)) From `gamemodule_tick` unless the game-state word's bit 0x01: 11 to 12; 0 and 12 to 0, recording (a key frame every 60 ticks), or, with the finish request and `+0x608` clear, the recording closed and 13; on the request `+0x624` a play-back (2); 9 to the looping play-back (1); 4–8 to 3. The play-back's steps (`0x26FB78`, `0x26F8B0`) not read. |
| `0x270020`–`0x2703E0` (10) | — | skim | Replay methods called by the replay's own code (`0x26F1D0`, `0x26F5C8`, `0x26FB78`) and the results screens (`0x2703E0`); `0x270118` read below. |
| `0x270118` | `replay_step` | read | The replay's tick: seek, advance, stop or loop. |
| `0x270418` | `replay_race_end` | read | At the race's end: the loop's clean-up, state 0xD. |
| `0x270458`–`0x270C40` (18) | — | skim | The replay's hooks from the riding code and native 85, its accessors, the two calls from the GameModule's load (`0x270C20`, `0x270C40`). |
| `0x270C48` | `replay_alloc_write_buffers` | read | `WriteBlock` (16 KB), `WriteTmp` (50 KB). |
| `0x270CA0`–`0x271430` (15) | — | skim | Saving and loading replays (callers the replay menus `0x1D59E8`, `0x1D5DC0`, `0x1FDEA8`–`0x1FE938`). |
| `0x271480` | `replay_load_saved` | read | A saved replay into the Replay object. |
| `0x2715D0`–`0x2722E0` (17) | — | skim | The replay's serializer (`0x271610`), `ReplayCache` (vtable at `0x4811E8`), the small heap the NIS tracks allocate from (`0x272030`, `0x2720D0`). |
| `0x2750E0`–`0x2751C0` (2) | — | skim | `tScriptAnimBankInfo` list; its method. |
| `0x275228` | `scriptanim_bank_add` | read | An `.afl` into the anim database's bank table (`cAdfDataSource`). |
| `0x275378`–`0x2755E8` (7) | — | skim | Bank lookups, `tDataInstanceInfo`, data-source records. |
| `0x275648` | `scriptdata_source_open` | read | A data file or BIG handed to the engine's file handler. |
| `0x275748`, `0x275830` | — | skim | Data-source lookups. |
| `0x2758C0` | `scriptdata_open_big_entries` | read | Each file in a BIG (recursively) to the handler. |
| `0x2759F8`–`0x275B00` (5) | — | skim | Data-source records' allocation. |
| `0x277C30` | — | skim | A data slot cleared. |
| `0x277C48` | `scriptengine_new` | read | The script engine. |
| `0x277DE0` | — | skim | Its destroy. |
| `0x277F38` | `scriptengine_init` | read | `scmaster.dat` and its names. |
| `0x278030` | — | skim | Shutdown's part (from `0x228008`). |
| `0x278080` | `scriptengine_race_setup` | read | Setup records, `scdat_main.big`, the players. |
| `0x2782B8`–`0x278440` (3) | — | skim | The GameModule's leave, enter and may-leave parts. |
| `0x2782B8` | `scriptengine_race_leave` | read | The leave part (2026-10-09): the players' and records' clean-up, the NIS and idle players freed (`+0x54C`, `+0x624`, `+0x544`), then `fx_set_nis_playing(0)` (gp+0xA84) and `nis_stop`; the lists' pointers cleared. |
| `0x278C90` | `nis_play` | read | `(engine, player)`: `+0x550` = the player, `fx_set_nis_playing(1)` (gp+0xA84, which `fx_view_step` reads: [effects.md](effects.md)), then the player starts its sequence (`0x2760B0` on `+0x54C` + 0xCC × player); unless that answers 3 (playing), `+0x550` = 2 (none) and `fx_set_nis_playing(0)`. From gameflow's states 1, 5, 10 and 14 and `gamestate_setup_nis_mode` ([gameflow.md](gameflow.md)). |
| `0x27BCB8` | `nis_stop` | read | Unless `+0x550` is 2: `+0x550` = 2, the skip's debounce `+0x554` = 0, the music told (`0x28E5B0` on the sound object), `fx_set_nis_playing(0)`. From `scriptengine_tick` (a player state other than 3), `scriptengine_race_leave` and `0x278DC8`. |
| `0x278448` | `scriptengine_tick` | read | Players, records, the skip, the HUD. |
| `0x278640` | `scriptengine_poll_loads` | read | Finished async files attached. |
| `0x2786E8`, `0x278708` | — | skim | The GameModule's draw part; a reset (from `0x230170`). |
| `0x278738`, `0x278780` | `scriptengine_nis_block_attach`, `…_detach` | read | Kind-18 blocks by course slot. |
| `0x2787C0` | — | skim | Clean-up. |
| `0x2788C0` | `scriptengine_load_event_files` | read | `scfilter<event>.dat` and `scdat_<event>.big`. |
| `0x278A00`–`0x2794C8` (36) | — | skim | The engine's interface to gameflow (`0x233B28`–`0x236E18`; its channels' wrappers in [nis.md](nis.md)), the HUD (`0x279008`), native 36 (`0x278BF8`). |
| `0x2794F0` | `scriptengine_load_nis_big` | read | `%08d.big` into a free slot (`scriptdata_slot_free` `0x27B250`: the first of 2–9 neither busy nor holding a source; −1 when none), through the engine's vtable `+0x3C` from `scriptdb_slot_new` (`0x281EC8`) for a script not registered: its slot in state 1 until the poll attaches it (`scriptdb_slot_loaded`); `scriptdb_release` (`0x282268`) lets it go with the script's last slot (`+0x4C`, `scriptengine_slot_release_id` `0x2795B0`). A NIS player whose first entry's slot is in state 1 loads (1, `nis_player_prepare` `0x275F98`, `nis_player_load_tick` `0x2774A0`), and one ending a script while its next's slot is in state 1 freezes (`nis_player_freeze_if_loading` `0x277408`: the absolute pause). Ported 2026-10-14 (`ssx3_race::nis::Library::own`, `Nis::poll_loads`). |
| `0x279568`, `0x2795B0` | — | skim | Data-source vtable methods. |
| `0x2795E8` | `scriptengine_file_loaded` | read | `scr`, `anm`, `snd` by name. |
| `0x279708`–`0x279A08` (3) | — | skim | Data-source methods; `0x279798` a script's setup. |
| `0x279A28`, `0x279AD0` | `scriptengine_object_add`, `…_remove` | skim | Script objects of kind 1 and 2 into the per-player blocks. |
| `0x279B78`–`0x27A7A8` (15) | — | skim | Vtable `+0x24`; a rider by byte id (`0x279C40`, for the cameras); the script handler's methods (`0x27A3D8`–`0x27A518`); the event's end and DJ calls (`0x27A588`, [sound.md](sound.md)) and other gameflow calls. |
| `0x27ADE8` | `nis_choose` | read | A script for a situation by cast, play count and chance. |
| `0x27AF90`, `0x27B098` | `scriptengine_slot_load`, `…_async` | read | A data slot loaded at once or by the async reader. |
| `0x27B138`–`0x27B300` (5) | — | skim | Slots: free one, attach (`0x27B300`), release. |
| `0x27B3D8` | `scriptengine_filter_loaded` | read | The filter file's offsets made pointers. |
| `0x27B478`–`0x27BAB8` (5) | — | skim | Slot and record helpers. |
| `0x27BAE0` | `nis_cast_masks` | read | The 21 role words. |
| `0x27D578`, `0x27D600` | — | read | `ScriptObjCam`'s activate and deactivate ([camera.md](camera.md); the rest of the script objects, cameras and riders' controls in [nis.md](nis.md)). |
| `0x3A42F8`–`0x3A61B8` (114) | — | skim | The UI framework's tail ([ui.md](ui.md)): its element base's flag setters (`+0x14` bits 1–5) and accessors, empty and constant methods shared by ~100 vtables (`0x3A5600`–`0x3A5690`), list unlinks (`0x3A43B8`), constructors, two static initializers. |
| `0x3A61D8` | `world_new` | read | The World and its three parts. |
| `0x3A6290` | `world_delete` | read | Its parts destroyed; gp+0x16E0 cleared. |
| `0x3A6330` | — | skim | Calls `world_reset_instance_flags`. |
| `0x3A6350` | `world_reset_instance_flags` | read | Default instance flags for every loaded location. |
| `0x3A6478` | `world_tick` | read | `worldcache_tick`. |
| `0x3A6498` | `world_sdb_find_locations` | read | Which of a list of names a world's `.sdb` has (from the front end `0x17A8A0`, `0x17A9E8`). |
| `0x3A6630` | `world_open` | read | The cache opened on a world. |
| `0x3A66F8`–`0x3A6828` (8) | — | skim | The world's accessors by location (the location objects' lists, an instance's entry: [scripts.md](scripts.md)); `0x3A66C8` and `0x3A6838` are read in [scripts.md](scripts.md) and [world.md](world.md). |
| `0x3A6850`, `0x3A6868` | — | skim | The table at the World's `+0x00` by index; a location object's script by reference. |
| `0x3A68A0` | `stream_man_new` | read | Buffers and the async reader. |
| `0x3A6970` | `stream_man_delete` | read | |
| `0x3A69E8` | `stream_man_set_file` | read | The owner, and the file name (a bar, the name, `.ssb`). |
| `0x3A6A28` | `stream_man_reset` | read | Fields cleared, paced at 100 KB/s. |
| `0x3A6A88` | `stream_man_free_buffers` | read | |
| `0x3A6AD8` | `stream_man_request` | read | A page's read up to `CEND`. |
| `0x3A6B60` | `stream_man_cancel` | read | |
| `0x3A6BA8` | `stream_man_set_rate` | ported | Bytes a second → ticks per chunk. |
| `0x3A6BE8` | `stream_man_tick` | ported | Paced chunks, decompressed and parsed. |
| `0x3A6D68` | `stream_man_decompress` | read | RefPack (`0x3B4348`). |
| `0x3A6D88` | `stream_man_parse_blocks` | read | Block headers, memory, copies. |
| `0x3A70E8` | `worldmem_pool_init` | read | A pool of fixed blocks. |
| `0x3A7210`–`0x3A7368` (6) | — | skim | Pool destroy, take, give back; section allocator init and destroy. |
| `0x3A73C8` | `worldmem_section_alloc` | read | Aligned bump allocation over a location's blocks. |
| `0x3A7570` | `worldmem_new` | read | The three pools. |
| `0x3A75F8` | — | skim | Its destroy. |
| `0x3A7668` | `worldmem_location_open` | read | A location's section allocator on a pool. |
| `0x3A76E8` | — | skim | A location's section allocator closed. |
| `0x3A7728` | `hullpage_new` | read | A page's block list. |
| `0x3A7780` | — | skim | Its destroy. |
| `0x3A77D8` | `blocktable_new` | read | Entries by kind from 28 counts. |
| `0x3A78D0` | — | skim | Its destroy. |
| `0x3A7920` | `worldcache_new` | read | Zones, reader, the 6-tick life. |
| `0x3A7988` | — | skim | Its destroy. |
| `0x3A79E8` | `worldcache_close` | read | Everything unloaded and freed. |
| `0x3A7AE0` | — | skim | `worldcache_close` (from `world_open`). |
| `0x3A7B10` | `worldcache_open` | read | Index, tables, handler, reader, zones. |
| `0x3A7CF8` | `worldcache_location_open` | read | A location's allocator and block table. |
| `0x3A7D80` | `worldcache_location_close` | read | |
| `0x3A7DE0` | `worldcache_tick` | read | Zones, pages, reader. |
| `0x3A7E18` | `worldcache_pages_init` | read | |
| `0x3A7E80` | `worldcache_pages_drop_all` | read | |
| `0x3A7F98` | `hullpage_want` | ported | |
| `0x3A8018` | `hullpage_release` | ported | |
| `0x3A8048` | `hullpage_pin` | ported | |
| `0x3A8078` | `hullpage_unload` | read | Its blocks released, newest first. |
| `0x3A8168`, `0x3A8188` | `hullpage_is_loaded`, `hullpage_is_free` | ported | |
| `0x3A81A0` | `hullpage_set_loaded` | ported | State 3. |
| `0x3A81B8` | `hullpage_tick` | ported | Stale pages, the frame wait, the next load. |
| `0x3A83F8` | `hullpage_flush_unwanted` | ported | |
| `0x3A8518` | — | skim | Calls it; no callers. |
| `0x3A85E0` | `worldcache_block_alloc` | read | Repeats, memory by kind. |
| `0x3A8820` | `worldcache_block_done` | read | The handler's load; the entry. |
| `0x3A8970` | `worldcache_block_release` | read | The handler's unload at 0. |
| `0x3A8A60` | `worldcache_location_mark_patches` | read | Patch flag 0x40. |
| `0x3A8AD0` | `zones_new` | read | `zones_init`. |
| `0x3A8B08` | — | skim | The zone manager's destroy. |
| `0x3A8B50` | `zones_open` | read | Index offsets made pointers. |
| `0x3A8CD0` | — | skim | Empty. |
| `0x3A8CD8` | `zones_init` | read | |
| `0x3A8DA8` | `zones_tick` | ported | Location states; the views. |
| `0x3A90A8`, `0x3A9110` | `zones_release_pages`, `zones_pages_freed` | ported | A tree's pages released; all free? |
| `0x3A91A8` | `zones_view_set` | ported | A view's centre and radius. |
| `0x3A9230`, `0x3A92C0` | `zones_view_radius`, `zones_view_radius_all` | ported | The loaded radii. |
| `0x3A9350`, `0x3A9370` | `zones_location_count`, `zones_location` | read | |
| `0x3A93A8`, `0x3A93E0` | `zones_location_is_loaded`, `…_is_unloaded` | ported | |
| `0x3A9418`, `0x3A94A8`, `0x3A9528` | `zones_location_load`, `…_unload`, `…_activate` | ported | |
| `0x3A95E8`, `0x3A9600` | `zones_page`, `zones_page_count` | read | |
| `0x3A9610`, `0x3A9708` | `zones_box_loaded`, `zones_box_walk` | read | Is everything touching a box in? |
| `0x3A98B0` | `zones_view_refresh` | ported | |
| `0x3A99A0` | `zones_box_distance` | ported | |
| `0x3A9B78` | `zones_view_walk` | ported | Pages wanted by distance; loaded radius. |
| `0x3A9E40`–`0x3AA830` (19) | — | skim | The block handler's base constructor and its per-kind link methods (references resolved in place; `chunkresolve_link_model_objects` `0x3AA380` read). |
| `0x3AA8E8`, `0x3AA938` | `chunkresolve_new`, `chunkresolve_delete` | read | |
| `0x3AA990`, `0x3AA9B0` | — | read | Its init (World, octree, 788); an empty method. |
| `0x3AA9B8` | `chunkresolve_block_loaded` | read | By kind (above). |
| `0x3AAFE8` | `chunkresolve_block_unloaded` | read | By kind (above). |
| `0x3AB990`–`0x3AC058` (8) | — | skim | Models' and instances' link methods (`0x3AB990`, `0x3ABDF8`) and their helpers; the instance's (`0x3ABDF8`, `0x3ABEA8`, `0x3AC058`) read in [render.md](render.md). |
| `0x3AC318` | — | skim | `cWScriptCache`'s constructor. |
| `0x3AC350` | `wscache_set_locations` | read | |
| `0x3AC440`–`0x3AC530` (3) | — | skim | Its destroy; poll all; open a location's file. |
| `0x3AC560` | `wscache_attach_block` | read | |
| `0x3AC588`–`0x3AC5C0` (3) | — | skim | A location's block (from the scripts `0x307D60`…); slot init and destroy. |
| `0x3AC620`, `0x3AC708` | `wscript_file_poll`, `wscript_file_open` | read | The `.ssf` path (unused). |
| `0x3AC7A0` | `wscript_location_attach` | read | |
| `0x3AC7E0` | — | skim | A location slot cleared (from the scripts' `0x308D08`). `0x3AC828` and `0x3ACC70` are read in [scripts.md](scripts.md). |
| `0x3ACCD8`, `0x3ACCE8` | — | skim | The GameModule (gp−0x848's `+0x84`); its `+0x8C`. |
| `0x3ACCF8` | `world_location_unloaded_refresh` | read | Riders' references after an unload. |
| `0x3ACD80`–`0x3AD798` (5) | — | skim | An effects hook (`0x2E2510`); an empty printf; `streaming_static_init` (`0x3ACDE0`: constant vectors into `0x508A80`…); the base handler's destroy; an empty method. |
| `0x3AD7A0`–`0x3AD8F0` (8) | — | skim | The location objects' accessors ([scripts.md](scripts.md)); the static constructor. |
| `0x3AD910`–`0x3AD9E0` (4) | — | skim | AV stream constructors: video only, video and audio files, two unused. |
| `0x3ADA18` | `av_stream_init` | read | Buffers, chunk filters, the open. |
| `0x3ADE50` | — | skim | Its destroy. |
| `0x3ADFA0` | `av_stream_start` | read | Audio buffer, codec, clock, first frame. |
| `0x3AE218` | `av_stream_next_frame` | read | |
| `0x3AE268` | — | skim | |
| `0x3AE2D0` | `av_stream_frame_due` | read, ported | (clock + lead) × 0.001 × the codec's rate ≥ frames taken + 1. |
| `0x3B0110` | `av_codec_frame_rate` | read | The codec's (`+0x14`) frame rate through its vtable's `+0x2C` (the method not followed); 0 without a codec. |
| `0x289B08` | `sound_take_intro_dj` | read | The sound object's `+0x6C88` returned and cleared (1 from `0x284990`): the DJ's intro, once. |
| `0x3AE3B0` | `av_stream_status` | read | |
| `0x3AE3D8`–`0x3AE4C8` (4) | — | skim | Prefill, audio start, play, pause. |
| `0x3AE4F0` | `av_stream_clock_ms` | read, ported | The timer, nudged to the audio (*Its clock*; `ssx3-game`'s `ui/movie.rs`). |
| `0x3AE620`–`0x3AFFF0` (36) | — | skim | The audio buffer (`AV::audiobuff`, `0x3AE890`), the read callbacks given to the codec (`0x3AE808`, `0x3AE870`), the decoder's ring and helpers. |
| `0x253368` | `movie_player_draw` | read | The frame shown (the texture's `+0x24`) and `+0x40` cleared, or the last drawn again (`+0x2C`). |
| `0x253EE8`, `0x2543A8` | `vidtex_init`, `vidtex_draw` | read | The video texture (vtable `0x47FBF0`): 16-pixel strips, centred at scale 1 until `movie_player_begin` puts it at (0, 0) scaled to the screen; drawn under an orthographic view of the screen's size (`render_set_ortho`: it fills the current viewport, which only `render_set_viewport` clamps to the screen window; `femodule_draw` sets none before a movie), colour 0x80, in the layer the player's `+0x30` gives (`movie_player_begin` passes it to `vidtex_new`; the FEModule's black quad before a movie is layer 9), the state's other words the stack's top (re-read 2026-10-20). |
| `0x277B00`, `0x277B10` | `nis_entry_is_movie`, `nis_movie_record` | read | A queue entry from situation 0x1D is a movie; its record (`0x481D4C` anamorphic, else `0x481DEC`, + situation × 0x1C). |
| `0x278B48`, `0x275B00` | `nis_queue_plain`, `nis_player_queue_plain` | read | `(engine, channel, situation, flags)`: an entry without a cast at the queue's end. |
| `0x283540`, `0x283610`, `0x2836D0` | `nis_video_close`, `nis_video_open`, `nis_video_play` | read | The script engine's video player (`+0x500`): a movie opened by its path; played with the screen mode set to 0 and the voices paused; closed, both put back (*The back country's movies*). |
| `0x3AE890` | `av_audio_create` | read | The AV stream's audio: a stream voice (`0x3B7988`) at the default play options (`0x3B9B70`), started (`0x3B7938`). |
| `0x3B07A8`, `0x3B0B08` | `rcmp_mpeg_open`, `rcmp_get_picture` | read | Sony's MPEG library set up for the frame size; each picture asked for as RGB32 (`mpeg_get_picture_rgb32`, `0x402600`; [movie.md](../formats/movie.md), *The colour*). |
| `0x3B0048`–`0x3B0348` (15) | — | skim | The video decoder's front: the codec made through a factory; frame number, rate, decode; static init. |
| `0x3B0430`–`0x3B0D38` (14) | — | skim | The RCMP decoder object (vtable `0x456458`; `RCMP::mpegbuff`, `RCMP::chunkbuff`). |
| `0x3B0D40`–`0x3B1F90` (28) | — | skim | MPEG-2 parsing: sequence, GOP, picture and extension headers; the bit reader (`0x3B0E50`, 104 callers). |
| `0x3B2078`–`0x3B3FC8` (30) | — | skim | Picture decoding and output: `SHP` images (`0x3B25B8`), `unShp`/`undxt` (`0x3B30C8`), tables. |
