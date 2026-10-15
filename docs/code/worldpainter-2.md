# The worldpainter area, second pass: the music player's tail, the settings' methods, the memory card device

The functions in `0x2B4000`–`0x2C8000` that [worldpainter.md](worldpainter.md) left skimmed (round of 2026-10-12): 340 functions, read as PLAN.md §4 asks (decompiled or disassembled, constants and gp words resolved, callers found with `code-calls`/`code-refs`, vtable slots mapped from the words that point at them). worldpainter.md's prose stays the reference for the triggers, the WorldPainter's block, query and settings; this doc adds what each remaining function does. Most of the range turns out not to be the WorldPainter at all: the music player's tail, out-of-line sound helpers, the PS2 memory card device (`cPS2MemCard`) under the card manager of [gameflow.md](gameflow.md), EA's platform hooks (threads, mutexes, memory), a locale string table and a clock.

## The music player's tail (`0x2B4198`–`0x2B4818`)

The player is the sound object's `+0x118` ([sound.md](sound.md), *Music*): `+0x408` the playing song, `+0x418` cues on, `+0x3F0` the current index, `+0x3F8` the playlist mask, `+0x5434` a map buffer and `+0x5438` its asynchronous read, `+0x5440` the listener interface (vtable `0x482FF8`: `+0x08` `0x28C158`, `+0x10` `music_play_named`, `+0x18` `music_event`, `+0x20` `music_cue`; each slot a s16 `this` offset then the function). A song (`SongInstance`): `+0x00` its config, `+0x34` its loop bank, `+0x4C` its loop flag, `+0x50` **has a loop bank** (`music_tick` runs `song_loop_bank_tick` only while it is set), `+0x58` its tag, `+0x5C` the event lock.

**The beat timers never run.** Three timer records of the player (`0x4A31D0` → `0x2B4468`, `0x4A31D8` → `0x2B4268`, `0x4A31E0` → `0x2B44E8`, each with `this` offset 0x118 and −1: a plain function) are started only by `0x2B4198` and `0x2B4200`, which nothing calls (sound.md says the same). `0x2B4468` waits for the song's loop bank to load (bank record `+0xACC` + 0x60 × bank, state 2 retries), then `music_beat_timer_start` (`0x2B4290`) arms `0x4A31D8` for the milliseconds to the next beat with the song, a random phrase start (`song_random_phrase_beat` `0x2B2228`: rand % (PhrasesPerBank − 1) × BeatsPerPhrase), the beat count + 1 and the beat length; `0x2B4268` hands that timer to the listener's `+0x08` (`0x28C158`, a sound started on the beat, no callers). Nothing a player hears.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2B4198` | `music_loop_wait_start` | read | No callers. With a song whose `+0x4C` is clear: sets it and starts timer `0x4A31D0` with no delay (`timer_sound`). |
| `0x2B4200` | `music_beat_timers_cancel` | read | No callers. With a song: cancels the timers of `0x4A31D0` and `0x4A31D8` (`timer_cancel` `0x2ADB08`), then `music_air_flag_clear`. |
| `0x2B4268` | `music_beat_timer_fired` | read | Timer `0x4A31D8`'s function: calls the listener's `+0x08` slot (`0x28C158`) with the timer still in `a1`. Never started. |
| `0x2B4290` | `music_beat_timer_start` | read | From `0x2B4468`. With a song: timer `0x4A31D8` in (ms to the next beat, truncated), arguments the song, a random phrase start (`0x2B2228`), the beats elapsed (`0x2B24A0`) + 1, the beat length in ms truncated (`0x2B23B8`: 60 / BPM × 1000), 0. |
| `0x2B43F8` | `music_loop_bank_arm` | read | From `music_start_race` (`0x28CE74`): the song's `+0x50` = 1, so `music_tick` hands its loop bank to PATH. |
| `0x2B4468` | `music_loop_wait_fired` | read | Timer `0x4A31D0`'s function: by the song's bank state: 1 (loaded) → `music_beat_timer_start`, end; 2 → again next time; others end. |
| `0x2B44E8` | `music_loop_busy_fired` | read | Timer `0x4A31E0`'s function: under the driver lock (`0x3B53F0`/`0x3B5428`), while the loaded loop bank's library id (`bank_lib_id` `0x2B9CB0`) is busy (`0x3B6120` = 1) it waits; else clears the song's `+0x4C` and ends. |
| `0x2B4590`, `0x2B45E0` | `song_ducks_to_loops`, `song_sedvalue` | read | A song config's DUCKTOLOOPS (`+0x94`) and SEDVALUE (`+0x98`). |
| `0x2B45F0` | `music_sedvalue` | read | No callers. With cues on and a song: its SEDVALUE; else −1. |
| `0x2B4648` | `music_ms_to_beat` | read | From the camera blocks' tick (`0x2813C8`, a cut on the beat): with cues on, under the driver lock, `0x2B2440(song)`: the beat length − fmod(the song's time, the beat length). The song isn't checked for null; 0.0 with cues off. |
| `0x2B46A0` | `music_preview` | read | From `fe_radio_answer`: a song config's PREVIEW (`+0xA0`) ≥ 0 is sent as an event (listener `+0x18`, `music_event`). |
| `0x2B4730` | `music_lock_events` | read | From `music_finish_cam` (with 1): the song's `+0x5C`. |
| `0x2B4748` | `music_read_map` | read | From `song_create`: cancels a read in flight (`0x3DF640`, `0x3DF528`), then reads the file's first 0x6400 bytes into `+0x5434`, asynchronously (`0x3DF298`, handle `+0x5438`) or at once (`0x3E16B8`). |
| `0x2B47C8` | `music_map_ready` | read | From `song_tick`: 1 when the read was synchronous or its asynchronous read is done (`0x3DF4D0` = 1); 0 with no read or one in flight. |
| `0x2B4810` | `music_map_buffer` | read | `+0x5434`. |
| `0x2B4818` | `playlist_has_current` | read | Bit (`+0x3F0`) of the mask `+0x3F8`. |

## Out-of-line sound helpers (`0x2B9060`–`0x2BAAF8`)

The audio's inline helpers, emitted once and never called. The request-frame stack they work on is the sound object's from `+0x1D8` ([sound.md](sound.md), *Starting a sound*): `+0x1C` the depth (`+0x1F4` of the sound object), `+0x20` the 0x18-byte records, `+0x24` + 4 × depth the position pointer, then pointers to per-depth arrays: `+0x34` copy-once, `+0x38` the volume, `+0x3C`, `+0x40` the callback record (8 bytes inline per depth), `+0x60` the rider, `+0x64` the listener, `+0x68`/`+0x6C` falloff and cutoff, `+0x70` four echo words, `+0x74` no attenuation, `+0x78` the reference volume, `+0x7C` a flag, `+0x80`, `+0x84`. A pushed frame copies the defaults (`+0x04`–`+0x1B`) and resets every field: echo (100, 0, 90, 50), reference 127, flag 1, the rest 0, the volume from the record's byte 0. A "request holder" (`+0x00` the sound object, `+0x04` and `+0x08` per-depth bank and slot arrays) wraps the stack for the bank-and-slot pushes.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2B9060` | `sndframe_defaults` | read | The library's default record (`0x3B9B70`) into the current depth; its tail (`0x2B9090`) copies the current record back to the defaults. |
| `0x2B90E0`, `0x2B92D8` | `sndframe_reset`, `sndframe_push` | read | Resets the current depth's fields as above; pushes a depth and resets it. The 1840 bytes from `0x2B92D8` hold more unsplit setters: pop (`0x2B94E0`), record bytes 1, 2, 3 and halves `+0x8`, `+0xA`, `+0xC` (`0x2B94FC`–`0x2B9948`), the volume clamped 0–127 into byte 0 (`0x2B9538`), scaled by a float (`0x2B95D0`, truncated, clamped) or by n/127 (`0x2B9710`), the four echo words, the position, copy-once = 1, the listener, the half `+0x14` held to 0–0xFFFF, the rider, `+0x3C`. |
| `0x2B9A08` | `sndframe_set_callback` | read | The 8-byte callback record into the depth's slot; the run after it (`0x2B9A38`–`0x2B9B4C`) sets `+0x74`–`+0x84`, sets, clears and reads `+0x94`, reads `+0x88`, returns the ticks since the last call × a gp float (gp−0x441C), and reads `+0x8E0`–`+0x8EC`; `0x2B9B50` peeks a ring's head (−1 when empty). |
| `0x2B9B98`, `0x2B9BB8` | — | read | `0x289B18(x, 0)` and `(x, 1)` (the bank memory's release hook). |
| `0x2B9C30` | `bank_busy` | read | Under the driver lock: a loaded bank whose library id is busy (`0x3B6120` = 1). Before it, `0x2B9BD8`, `0x2B9BF0`, `0x2B9C10`: a bank record's state; state 1; state 2. |
| `0x2B9CB0` | `bank_lib_id` | read | A bank record's library id (`+0x04`) when loaded (state 1), else −1. Its tail (`0x2B9CE0`, `0x2B9D00`) sets the holder's bank or slot for the current depth. |
| `0x2B9D20`, `0x2B9F30`, `0x2BA170` | `sndreq_push`, `sndreq_push_bank`, `sndreq_push_bank_slot` | read | Through a holder: a pushed frame; and its bank; and its slot. |
| `0x2BA3D8` | `sndreq_play` | read | Push, bank, slot, `sound_start`. In two base vtables' `+0x0C` slot (`0x483168`, the crowd's base, and `0x4833B8`, `MIDIBANKS`'), which the sound object's own vtables replace; no call reaches it. |
| `0x2BA648` | `sndreq_play_volume` | read | Push, bank, slot, the volume clamped 0–127, `sound_start`. |
| `0x2BA960` | `music_song_voice` | read | The song's voice (`0x2B21B0`) or −1; around it player accessors: the song (`0x2BA958`), the song count, `+0x3E8`, the ADDTOFE count, the current song's name, the current index (`0x2BA988`–`0x2BA9B8`). |
| `0x2BA9C0` | — | read | `0x2B2578(song, player)`; then (unsplit) cues on, cues off, the mask saved to and read from `+0x400`, the current index set, the last cue (`0x2BA9E0`–`0x2BAA10`). |
| `0x2BAA18`, `0x2BAA20` | — | read | −1 and 0: the `+0x14` and `+0x1C` slots of the base vtable `0x4831E0`. After `0x2BAA20` (unsplit, to `0x2BAAF8`) the sound object's accessors: a category record (`+0x158` + 20i), a channel (`+0x1C` + 0x54i), the DJ marks (`+0x5790` 0, `+0x6254` and `+0x578C` 1), `+0x598C`, `+0x5FB0`, the radio mode, the custom list, `+0x6234`–`+0x6474`. |

## The WorldPainter's statics and debug view

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2BAC10`, `0x2BAE08`, `0x2BC208`, `0x2C13B0` | — | read | Static initialisers (from the list at `0x43CA88`), each its unit's initialiser with (1, 0xFFFF): `0x2B8540`, `0x2BACD8`, `0x2BB960`, `0x2C0898`. |
| `0x2BB960` | `wp_static_init_tables` | read | The setting classes' unit: its own copy of the type words (gp+0x22F0–0x2358: 0, 0x101 … 0xD0D) and tables at `0x4D3CB8`–`0x4D4038` (vec4s of 1.0, 0.5, 0 and gp constants `0x49E658`–`0x49E764`). Nothing reads the tables (`code-refs`: only these stores). |
| `0x2C0898` | `wp_static_init_palette` | read | The quadtree unit's: 97 floats (fractions like 0.4999, 0.1295, 0.2243 from gp `0x49E7EC` on) into `0x4D4038`–`0x4D43A8`, read by nothing. Probably the WorldPainter tool's colours. |
| `0x2BAE28` | `wp_name_differs` | read | Two 8-byte names (light sets) differ: 1, else 0. Lighting's equality (`0x2BDB58`) calls it four times. Not a colour compare. |
| `0x2BAE58` | `wp_man_new` | read | The `cWorldPainterMan` (from the stream's set-up `0x3A61D8`): `+0x04` = 0. |
| `0x2BB3E0` | `wp_debug_draw` | read | The debug menu's draw hook (`0x38F350`, *Visual Effects Test Menu*, `dbgmenu_vfx_test` `0x248338`): `wp_debug_draw_layer` on the GameModule's first view. |
| `0x2BB408` | `wp_debug_draw_layer` | read | While gp+0x13DC is on (the menu's toggle, `0x248338`): the current location's (gp+0x788) block; its layer gp+0x13E0 held to 0 … count − 1; with a quadtree, pushes the renderer's matrix (an identity, `0x500E20`), sets four green vertices, and draws the map's square from its origin to origin + 32,768 / scale (`wp_debug_draw_node` from the root), then pops. |
| `0x2BB650` | `wp_debug_draw_node` | read | A branch: halves the square (the VU's (a + b) / 2) and recurses into its four children in order; a leaf: a closed outline of five points at the height of the first view's camera, drawn as a line strip (kind 5, the renderer's `+0x24C`). |

## The settings' methods

The fourteen setting classes (vtables `0x485468` − 0x238 k for type k: Music, Mix, Ambience, Speech, Camera, Fog, LightGlow, ScreenTint, SkyBox, Sun, Surface, Lighting, Weather, Danger). Each vtable has a getter slot for every value of every class; a class fills its own and leaves the rest on a shared stub that returns null.

**Constructors.** Mix, Ambience and Speech start their value (current and target) at −1; LightGlow its seven values at (1, 1, 1, 1, 1, 0, 0); SkyBox 0.0; Surface 1.0; Lighting its four names empty (the eight zero bytes at gp+0x2360, written to the target then copied to the current) and its floats 1.0 and 0.75; Danger an int 0 and a float 0.0. Every one sets the distance to −99999 (its own gp copy, `0x49E770`–`0x49E7BC`), so the first query snaps.

**Blends** (`+0x214`, read: Mix, Ambience, Speech, LightGlow, Surface): the hook `+0x21C` (empty) before and after; with f² = f × f, each value = f² × the record's + (1 − f²) × the current, in that float order (ints converted, then truncated), the target the record's value. LightGlow loads all seven current values before storing any.

**Reads and writes** (`+0x20C` and `+0x204`, [worldpainter.md](worldpainter.md)'s `wp_music_read`/`_write`): for each value in order, its current word (4 bytes; a Lighting name 8) through the stream's `+0x14` (read) or `+0x0C` (write), then the object's distance word, again after each value. No caller found for either slot.

**Getters** (`0x2C11B8`–`0x2C13A8`): each returns a pointer to one current value: Music `+0x08`, `+0x10` (`0x2C11B8`, `0x2C11C0`); Mix, Ambience, Speech, Camera `+0x08` (`0x2C11C8`–`0x2C11E0`); Fog `+0x08`–`+0x30` (`0x2C11E8`–`0x2C1210`); LightGlow `+0x08`–`+0x38` (`0x2C1218`–`0x2C1248`); ScreenTint (`0x2C1250`–`0x2C1278`); SkyBox `+0x08` (`0x2C1280`); Sun `+0x08`–`+0x48` (`0x2C1288`–`0x2C12C8`); Surface `+0x08` (`0x2C12D0`); Lighting's names `+0x08`, `+0x18`, `+0x28`, `+0x38` and floats `+0x48`, `+0x50` (`0x2C12D8`–`0x2C1300`); Weather `+0x08`–`+0x98` (`0x2C1308`–`0x2C1398`); Danger `+0x08`, `+0x10` (`0x2C13A0`, `0x2C13A8`).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2BC228`–`0x2BC418` (63) | `wp_getter_none` | read | The getter slots a class doesn't own: return 0. Each is in all fourteen vtables. |
| `0x2BC450`, `0x2BC478`, `0x2BC4A0` | `wp_mix_new`, `wp_ambience_new`, `wp_speech_new` | read | Values −1, −1 (vtables `0x485230`, `0x484FF8`, `0x484DC0`). |
| `0x2BC558`, `0x2BC610`, `0x2BC6A8` | `wp_lightglow_new`, `wp_skybox_new`, `wp_surface_new` | read | (1, 1, 1, 1, 1, 0, 0); 0.0; 1.0 (vtables `0x484718`, `0x4842A8`, `0x483E38`). |
| `0x2BC6D8`, `0x2BC8F8` | `wp_lighting_new`, `wp_danger_new` | read | Empty names, 1.0, 0.75; 0, 0.0 (vtables `0x483C00`, `0x483790`). |
| `0x2BC9F0`, `0x2BCA90`, `0x2BCB30` | `wp_mix_blend`, `wp_ambience_blend`, `wp_speech_blend` | read | One int, blended in floats and truncated; identical code. |
| `0x2BCD90`, `0x2BD240` | `wp_lightglow_blend`, `wp_surface_blend` | read | Seven floats; one float. |
| `0x2BD3C0` | `wp_weather_blend` | read | As [worldpainter.md](worldpainter.md) (nineteen floats). |
| `0x2BE0A0`, `0x2BE108`, `0x2BE170`, `0x2BE1D8`, `0x2BE240`, `0x2BE3C0`, `0x2BE578` | `wp_mix_read`, `wp_ambience_read`, `wp_speech_read`, `wp_camera_read`, `wp_fog_read`, `wp_lightglow_read`, `wp_screentint_read` | read | `+0x20C`: 1, 1, 1, 1, 6, 7, 6 values, each followed by the distance. |
| `0x2BE6F8`, `0x2BE760`, `0x2BE988`, `0x2BE9F0`, `0x2BEB70`, `0x2BEFC8` | `wp_skybox_read`, `wp_sun_read`, `wp_surface_read`, `wp_lighting_read`, `wp_weather_read`, `wp_danger_read` | read | 1, 9, 1, 4 names + 2 floats, 19, 2. |
| `0x2BF108`, `0x2BF170`, `0x2BF1D8`, `0x2BF240`, `0x2BF2A8`, `0x2BF428`, `0x2BF5E0` | `wp_mix_write`, `wp_ambience_write`, `wp_speech_write`, `wp_camera_write`, `wp_fog_write`, `wp_lightglow_write`, `wp_screentint_write` | read | `+0x204`, the same order through the stream's `+0x0C`. |
| `0x2BF760`, `0x2BF7C8`, `0x2BF9F0`, `0x2BFA58`, `0x2BFBD8`, `0x2C0030` | `wp_skybox_write`, `wp_sun_write`, `wp_surface_write`, `wp_lighting_write`, `wp_weather_write`, `wp_danger_write` | read | Likewise. |
| `0x2C0858` | `wp_debug_print_stub` | read | No callers: an empty variadic function (spills its arguments, returns the first). |
| `0x2C1180` | — | read | Empty (`jr ra`): the base vtable `0x4856A0`'s `+0x23C` slot. |
| `0x2C1188` | `wp_setting_delete` | read | The base class's destructor: vtable `0x4856A0`, freed (`0x317B78`) on flag bit 0. |
| `0x2C11B8`–`0x2C13A8` (64) | `wp_getter` | read | The getters above. |

## The quadtree builder (`0x2C13D0`–`0x2C1F38`)

The WorldPainter tool's painting code, left in; nothing reaches its entry points (`0x2C1678`, `0x2C1AD0`, `0x2C1EA0` have no callers). It builds the same tree the game reads (worldpainter.md, *The quadtree*): `+0x00` the scale (32,768 / the map's size), `+0x04`/`+0x08` the origin, `+0x0C` the nodes in use, `+0x10` the capacity, `+0x14` the root, `+0x18`/`+0x1C` the leaf outside the map, `+0x20` the nodes (8 bytes: a branch's four u16 child indices << 1 | 1, a leaf's two words), `+0x24` the free list.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2C13D0` | `qt_leaf_set` | read | A leaf's two words. |
| `0x2C13E0` | `qt_node_branch` | read | A node made a branch of four children (index << 1, bit 0 on the first). Unsplit after it: `0x2C1440` clears a leaf; `0x2C1450` the tree's constructor (scale = 32,768 / size, the origin, a root leaf and the outside leaf from the arguments). |
| `0x2C14F8` | `qt_node_alloc` | read | A node from the free list; when empty the array grows by 0x400 nodes (`QuadTreeNodeList`, copied, the old one freed) and the new ones are chained. |
| `0x2C1610` | `qt_children_free` | read | A branch's four children back to the free list; it becomes a leaf; the count − 4. |
| `0x2C1678` | `qt_paint` | read | Paints a square brush (x, y, size, the leaf's two words): off the map (u or v outside 0–0x7FFF) nothing; else `qt_paint_node` from the root with the brush's depth (0x8000 / (size × scale)). |
| `0x2C1728` | `qt_paint_node` | read | Recursive: at the brush's depth the node becomes a leaf with the value (its children freed); above it a leaf is split into four copies of itself and the path followed by u's and v's next bits; afterwards a branch whose four children are equal leaves merges back into one leaf. |
| `0x2C1AD0` | `qt_export` | read | Writes the tree out: a buffer of 0x28 + 8 × count bytes (`QuadTreeOutputBuffer`, filled with 0xDEADBEEF first), the header copied, the nodes renumbered depth first (`qt_compact`, a `QuadTreeRemapTable`), branches remapped, then every word passed through the caller's converters (three: floats, words, halves; for the big-endian copy) and `+0x10`, `+0x24` zeroed. |
| `0x2C1DB0` | `qt_compact` | read | Depth first: copies a node to the next output slot and notes its new index. |
| `0x2C1EA0` | `qt_count` | read | The nodes below a node, itself included. |

## Text helpers and EA's platform hooks (`0x2C2060`–`0x2C2C40`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2C2028` | `memcard_ps2_delete` | read | From the network config's destroy (`0x1B4050`), the card manager (`0x23D4C0`) and the network area (`0x2656E8`): the device's deleting destructor (vtable `+0x08`, flag 3). |
| `0x2C2060` | `ascii_to_sjis` | read | One ASCII byte as a full-width Shift-JIS character (bytes swapped into a u16): digits `0x824F`+, capitals `0x8260`+, lower case `0x8281`+, punctuation by the table `0x445550`/`0x445540`; others 0. For the save's title in `icon.sys` (the browser shows Shift-JIS). |
| `0x2C2158` | `sjis_to_ascii` | read | Back: `0x81xx` by the table at `0x445558`, `0x82xx` digits and letters by gp+0x7B8's three ranges; others 0. |
| `0x2C2590` | `str_lower` | read | Lower-cases a C string in place (from `fe_cheat_code`). |
| `0x2C25C8` | — | read | `0x3E4A80` (a kernel call; no callers). |
| `0x2C25E8`, `0x2C2620`, `0x2C2640`, `0x2C2668` | `gl_alloc`, `gl_free`, `gl_memcpy`, `gl_realloc` | read | GameLink's memory: allocate tagged `GAMELINK data`, aligned to 0x100 when asked; free (1 when freed); `memcpy`; realloc (null → allocate, size 0 → free and null, else `0x319900` under the global mutex `0x538500`). |
| `0x2C26F8`, `0x2C27D0`, `0x2C2830` | `gl_thread_new`, `gl_thread_delete`, `gl_sleep` | read | A thread: a 12-byte record and a stack (`threadstack`) started by `0x3E4CB0` at priority 0x63, freed on failure; freed; `0x3E4F80`. |
| `0x2C2850`, `0x2C2890`, `0x2C28C0`, `0x2C28E0` | `gl_mutex_new`, `gl_mutex_delete`, `gl_mutex_lock`, `gl_mutex_unlock` | read | A mutex (`mutex`, 0x10 bytes, `0x3E5280`); deleted (`0x3E52C8`); `0x3E52E8`; `0x3E5348`. |
| `0x2C2900` | `gl_hooks_fill` | read | No callers: fills a table of 22 function pointers: the above and C library routines (`0x415BB8`–`0x418AE8`). |
| `0x2C2A58`, `0x2C2A90`, `0x2C2AB0`, `0x2C2AD8` | `istr_alloc`, `istr_free`, `istr_memcpy`, `istr_realloc` | read | The same four tagged `ISTR data`. Unsplit after them: `0x2C2B68` a wide string's length and `0x2C2BA0` the ISTR hook table (no callers). |

## The PS2 memory card device (`cPS2MemCard`, `0x2C3CC8`–`0x2C6A98`)

The device under the card manager ([gameflow.md](gameflow.md), *The memory card and the saves*; the manager's `+0x434`), also made by the network configuration screen and the network area. 0x1500 bytes, vtable `0x4868E8` (base `0x486B58`). Every operation is a **state** (`+0x04`): entering one starts a libmc call, and the poll (`memcard_poll`, vtable `+0x1C`, each tick) waits for `sceMcSync` and moves to the next.

**libmc** (identified by their RPC numbers, the old MCSERV's): `0x409900` open (2), `0x409A28` mkdir (open with 0x40), `0x409A60` close (3), `0x409B18` seek (4), `0x409C80` read (5), `0x409D98` write (6), `0x409F50` sync, `0x40A088` getinfo (1), `0x40A278` getdir (0xD), `0x40A588` format (0x10), `0x40A658` delete (0xF), `0x40A770` flush (0xA). The last result is gp+0x868 (`0x4A32D8`); getinfo writes the card type, free space and formatted flag to gp+0x860, +0x864, +0x86C.

**Fields**: `+0x08` the title's line break (0x1C), `+0x0C` the port, `+0x10` a port asked for while busy, `+0x14` the slots (6), `+0x18` the open file (−1 none), `+0x1C` the slot of an operation, `+0x20` a size, `+0x24` the save's size, `+0x28` the slot being checked, `+0x2C` a buffer, `+0x30`/`+0x34` the icon's buffer and size, `+0x38` its host read, `+0x3C` idle this tick, `+0x40` a getinfo in flight, `+0x44`/`+0x48` a load or close asked for, `+0x4C` 5, `+0x50`, `+0x54` scan counts, `+0x58` the title, `+0x79` a path, `+0xB9` the directory, `+0xF9` a name, `+0x139` the search pattern; **per port** (`+0x17C` + 0x14 × port): the card type, free space (KB), the last result, formatted, changed; **per slot** (`+0x1A4` + 0x78 × slot): `+0x00` bad, `+0x04` corrupt, `+0x08` no room, `+0x0C` the directory's name, `+0x4C` the title (the browser's, back from Shift-JIS), `+0x6E` the date (sec, min, hour, day, month, year); `+0x480` one directory entry, `+0x4C0` up to 64 entries, `+0x14C0` the icon's host directory, `+0x14E0` an open mode, `+0x14E4`/`+0x14E8` a seek.

**Results**: getinfo's results −11…−19, −40…−49, −50…−59, −70…−79 become −10; a result outside −9999…−10 is then judged by the card type: a PS2 card (type 2) keeps it when formatted, else −2 (unformatted); any other card −10002 (not a PS2 card). −1 and −2 mark the port changed. An operation's −1 marks the port changed; −4 (not found) counts as success for mkdir and the deletes. The game's own codes: −10001 a short read, −10002 not a PS2 card.

**The saves on the card** (the manager names them, `BESLES-51697-…`): a directory per save holding the save file (named as the directory), `icon.sys` and `ssx1.ico`. `icon.sys` (0x3C4 bytes built at `0x5370F8`): `PS2D`, the title's line break (the given one, else twice the title's length), background transparency 0x60, the background colours, light directions, light colours and ambient from `0x445600`, `0x445640`, `0x445670`, `0x4456A0`, the title in Shift-JIS at `+0xC0`, and the three icon names (`0x4455F0`: all `ssx1.ico`). The icon is read from the host (`<icon dir>/ssx1.ico`); a slot is valid when the save file has the expected size and the icon is **73,144 bytes** (`0x486DC0`). A save needs ⌈size / 1024⌉ + 77 KB.

**The states** (enter / on completion):
- 0 idle (a getinfo each tick unless one is in flight); 1 error: the result kept for the port, buffers freed, an open file closed (→ 2).
- 3 → 4: select a port. 5 → 6 → 7: scan (getdir of the pattern, up to 6): slot i takes the entry whose name ends in the digit i + 1; then each slot with a name is checked: 8 open `/dir/icon.sys` → 10 read it (the title back to ASCII into the slot) → 9 close → 0xB getdir of `/dir/dir` (its size against `+0x24`, else bad; the date kept) → 0xC getdir of `/dir/ssx1.ico` (73,144 bytes, else corrupt) → the next slot; at the end `memcard_room_scan` marks the empty slots the free space can't take. 0xD, 0xE (the second and third icons, expected size 0) are never entered.
- 0x11 → 0x12: format (only an unformatted card).
- 0x13 → 0x36 → 0x37 → 0x3A → 0x3B: delete a slot's save: the save file, `ssx1.ico`, `icon.sys`, the directory.
- 0x14 → 0x24 → 0x25 → 0x26 → 0x27 → 0x28 → 0x29 → 0x2A → 0x2B: make a save's directory, create and write `icon.sys`, close, read the icon from the host, create, write and close `ssx1.ico`. 0x2C–0x33 (icons 2 and 3) are never entered.
- 0x15 → 0x16 → 0x17 → 0x34: write the save file (create, write the buffer, done); 0x18 its close.
- 0x1B → 0x1C → 0x1D → 0x35: read a save file (open, read; a short read is −10001); 0x1E its close.
- 0x22 → 0x23: does a slot's save file exist (getdir: 1 found, else the slot table cleared).
- 0x3C → 0x3D: a directory listing (64 entries, the count at `+0x54`); 0x3F → 0x40 open, 0x41 → 0x42 seek, 0x43 → 0x44 read, 0x45 → 0x46 write, 0x47 → 0x48 flush, 0x49 → 0x4A close, 0x4B → 0x4C mkdir, 0x4D → 0x4E delete: a raw file interface (the network configuration's).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2C3CC8` | — | read | Empty; from the GameModule's leave (`0x22FA88`). |
| `0x2C3CD0`, `0x2C3D78` | `memcard_ps2_init`, `memcard_ps2_reset` | read | The constructor (vtable `0x4868E8`) and the reset (`+0x14`): fields as above, port records and slots cleared, the libmc statics zeroed. |
| `0x2C3D08` | `memcard_ps2_destroy` | read | `+0x0C`: `memcard_close_now`, the icon buffer freed, the base vtable, freed on flag bit 0. |
| `0x2C3EC0`, `0x2C3F00` | `memcard_scan_wide`, `memcard_scan` | read | `+0x3C` (wide to ASCII, `wstr_to_ascii`, then `+0x34`) and `+0x34`: the pattern to `+0x139`; state 5. |
| `0x2C3F38` | `memcard_scan_step` | read | getdir(pattern, 6 entries, `+0x4C0`) → 6, or 1. |
| `0x2C3FB8`, `0x2C3FD8` | `memcard_check_slot`, `memcard_check_slot_step` | read | `+0x264`: the slot, state 0x22; then `/dir/dir`'s getdir → 0x23 or 1. |
| `0x2C4090`, `0x2C40B0` | `memcard_format`, `memcard_format_step` | read | `+0x44`: state 0x11; format → 0x12 or 1. |
| `0x2C4108`, `0x2C4138` | `memcard_delete_slot`, `memcard_delete_slot_step` | read | `+0x54`: the slot, state 0x13; the names, state 0x36. |
| `0x2C4128`, `0x2C4130` | `memcard_listed_size`, `memcard_set_save_size` | read | `+0x94`: the last entry's size (`+0x490`); `+0x9C`: `+0x24`. |
| `0x2C41A8` | `memcard_select_port` | read | `+0x2C`: the port; while busy (`+0x5C`) kept at `+0x10`, else state 3. |
| `0x2C4208` | `memcard_ack_change` | read | `+0x17C`: the port's changed flag cleared, and its result if −1. |
| `0x2C4248`, `0x2C42A0` | `memcard_make_save_dir`, `memcard_make_save_dir_wide` | read | `+0x114`, `+0x11C`: `/name` to `+0xF9`; state 0x14. |
| `0x2C42F8`, `0x2C4370` | `memcard_write_wide`, `memcard_write` | read | `+0x12C`, `+0x124`: `/name/name`, the buffer and size; state 0x15. |
| `0x2C43E8` | `memcard_write_slot` | read | `+0x134`: the slot's name, then `+0x124`. |
| `0x2C4448`, `0x2C4470`, `0x2C4480`, `0x2C4490` | `memcard_write_more`, `memcard_write_done`, `memcard_ask_close`, `memcard_close_file` | read | `+0x14C`: buffer and size, state 0x17; `+0x154`: state 0x34; `+0x164`: `+0x48` = 1; `+0x15C`: state 0x18. |
| `0x2C44B0`, `0x2C4528` | `memcard_read`, `memcard_read_slot` | read | `/name/name`, buffer, size, state 0x1B; `+0xEC`: by the slot's name. |
| `0x2C4580`, `0x2C45A8`, `0x2C45B8`, `0x2C45C8` | `memcard_read_more`, `memcard_read_done`, `memcard_ask_load_close`, `memcard_load_close` | read | `+0xF4`: state 0x1D; `+0xFC`: state 0x35; `+0x10C`: `+0x44` = 1; `+0x104`: state 0x1E. |
| `0x2C45E8` | `memcard_enter` | read | Enters a state and starts its call (the list above). 75 callers. |
| `0x2C4E08` | `memcard_getinfo` | read | getinfo(port) into the statics; `+0x40` = started, `+0x4C` = 5. |
| `0x2C4E68` | `memcard_busy` | read | `+0x5C`: a state other than 0, or a getinfo in flight. |
| `0x2C4E90` | `memcard_port_failed` | read | `+0x4C`: the port's result is −1, −3, −8…−10, −10001 or −10002. |
| `0x2C4EF8`, `0x2C4F58` | `memcard_port_result`, `memcard_error` | read | The port's result normalised (−10 for −8…−9999 and positives, else as kept); `+0x24C`: that ≠ 0. |
| `0x2C4F78`, `0x2C4FA0`, `0x2C5000` | `memcard_port_forget`, `memcard_scan_clear`, `memcard_entry_clear` | read | The port's type and free space cleared; the counts, entries and slots cleared; the one entry cleared. |
| `0x2C5028`, `0x2C5048`, `0x2C5060` | `memcard_not_ps2`, `memcard_free_kb`, `memcard_free_kb_current` | read | `+0x184`: result −10002; a port's free space; `+0xA4`: the current port's. |
| `0x2C5080`, `0x2C50D8`, `0x2C50F0` | `memcard_port_usable`, `memcard_formatted`, `memcard_changed` | read | `+0x1A4`: result −7, −10001 or −5…0; `+0x1C4`: formatted; a port's changed flag (from `0x2D3658`). |
| `0x2C5108` | `memcard_free_text` | read | From `0x2D3678`: formatted and result 0: `kT_MEMFreePS2` with the free KB (`wstr_sprintf`, a negative as 0); unformatted, result −2 or another: a space. |
| `0x2C51F8`, `0x2C5228`, `0x2C5248` | `memcard_slot_name`, `memcard_set_title`, — | read | A slot's name; `+0x16C`: the title (wide → ASCII) to `+0x58`; `+0x174`: empty. |
| `0x2C5250`, `0x2C5280`, `0x2C5298`, `0x2C52B0`, `0x2C52E8` | `memcard_slot_used`, `memcard_slot_set_bad`, `memcard_slot_set_corrupt`, `memcard_slot_broken`, `memcard_slot_no_room` | read | `+0x21C` a name there; `+0x144` bad; corrupt; `+0x20C` bad or corrupt; `+0x214` no room. |
| `0x2C5300` | `memcard_poll` | read | `+0x1C`: the tick (*The states*, *Results*); at its end a port result of −10 or −1 forgets the port, −10 or −2 clears the scan, and any state not stopped returns to 0. |
| `0x2C5E50` | `memcard_slot_text` | read | `+0x74`: a slot's line: `kT_MEMEmpty` when `+0x1AC` (`0x2D3538`, outside the range) says no; `kT_MEMUnavailable` without a card with room (`+0x1BC`, `0x2D3618`); `kT_MEMFileCorruptPS2` bad or corrupt; `kT_MEMNoFreeSpace` no room; the title when used; else `kT_MEMEmpty`. |
| `0x2C5FA8` | `memcard_room_scan` | read | Free KB (`+0xA4`) less the save's need (`+0xB4` of `+0x24`) for each empty slot in turn; those it can't cover get no-room. |
| `0x2C6088` | `memcard_close_now` | read | `+0x64`: waits out a getinfo (sync, blocking), clears the port, its record and the scan. |
| `0x2C6110` | `mc_result_is_lib` | read | A result in −9999…−10. |
| `0x2C6120` | `memcard_port_name` | read | `+0x234`: for ports 0 and 1, `kT_MEMMemDevicePS2` with the port + 1. |
| `0x2C61D0`, `0x2C61F8` | — | read | `+0x7C`, `+0x84`: a space. |
| `0x2C6220` | `memcard_newest_slot` | read | `+0x8C`: −1 without a card with room; else the slot with a save, not bad, corrupt or short of room, of the latest date (year, month, day, then seconds of the day; ties keep the first). |
| `0x2C63E0`, `0x2C6400` | `memcard_set_icon_dir`, `memcard_full` | read | `+0x13C`: the icon's host directory (unless the flag); `+0x254`: result −11. |
| `0x2C6428`, `0x2C6430`, `0x2C6438`, `0x2C6440` | — | read | `+0x1CC`, `+0x1D4`, `+0x1EC`: 1; `+0x1F4`: `+0x1EC` with the port. |
| `0x2C6470`, `0x2C6478`, `0x2C6480`, `0x2C64A0` | `memcard_block_size`, —, `memcard_kb_needed`, `memcard_save_kb` | read | `+0xC4` 0x4000; `+0xAC` −1; `+0xB4`: ⌈size / 1024⌉ + 77; `+0xBC`: that for `+0x24`. |
| `0x2C64D0`, `0x2C64D8`, `0x2C6508` | — | read | `+0x194` 0; `+0x19C` `+0x194` with the port; `+0xCC` −1. |
| `0x2C6510` | `memcard_use_port` | read | The port (also pending), state 3. From the network screens. |
| `0x2C6538`, `0x2C6570`, `0x2C65F0`, `0x2C6618` | `memcard_list`, `memcard_list_step`, `memcard_list_name`, `memcard_used_slots` | read | A listing (state 0x3C; getdir of 64 → 0x3D); an entry's name; `+0x6C`: the slots with a name. |
| `0x2C6690`, `0x2C66C8`, `0x2C6730`, `0x2C6750` | `memcard_open`, `memcard_open_step`, `memcard_close`, `memcard_close_step` | read | Raw open (name, mode; → 0x40, the file at `+0x18`); close (→ 0x4A). |
| `0x2C6788`, `0x2C67B0`, `0x2C6808`, `0x2C6828` | `memcard_seek`, `memcard_seek_step`, `memcard_flush`, `memcard_flush_step` | read | Raw seek, flush. |
| `0x2C6878`, `0x2C68A0`, `0x2C68F8`, `0x2C6920` | `memcard_read_raw`, `memcard_read_raw_step`, `memcard_write_raw`, `memcard_write_raw_step` | read | Raw read and write (buffer, size). |
| `0x2C6978`, `0x2C69B0`, `0x2C6A08`, `0x2C6A40` | `memcard_mkdir`, `memcard_mkdir_step`, `memcard_remove`, `memcard_remove_step` | read | Raw mkdir and delete. |

## A locale table, the clock and the Huffman decoder (`0x2C6A98`–`0x2C8000`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2C6A98` | `loct_delete` | read | From `fe_locale_free`: the file freed, then the table on flag bit 0. |
| `0x2C6AE8` | `loct_resolve` | read | A string's offset to its pointer (`0x3DB6B8` on the file). |
| `0x2C6B08` | `loct_find` | read | From `fe_locale_lookup`: a binary search of the sorted (hash, string) pairs; 0 when the hash lies outside the first and last or isn't there. |
| `0x2C6BC0` | `loct_load` | read | From `0x1959E0`: the language byte, the file loaded (`0x3E1418`), its count (`0x3DB528(file, 2)`), the `LOCT` chunk (else none) and each pair's string resolved. |
| `0x2C6CA0` | `clock_format_time` | read | No callers. Mode 0 `%02d:%02d:%02d`; 1 `… AM` before 12, else `… PM` with (hour % 13) − 12, which gives 0 for 12 and negative hours after 12: a bug, unreachable; other modes copy an unwritten buffer. |
| `0x2C6D60` | `clock_format_date` | read | No callers. Mode 0 `%04d:%02d:%02d` (year first), 1 and 2 `%02d:%02d:%04d` in two orders. |
| `0x2C6E28`, `0x2C6E88` | `clock_time`, `clock_date` | read | No callers. The clock advanced (`clock_update`), then hour, minute, second (`+0x08`–`+0x10`) or day, month, year (`+0x1C`, `+0x18`, `+0x14`). |
| `0x2C6EE8`, `0x2C6F30` | `is_leap_year`, `days_in_month` | read | Gregorian; February 28 or 29, months 1–7 odd 31, 8–12 even 31, the rest 30. |
| `0x2C6F88`, `0x2C7050` | `clock_add_days`, `clock_add_seconds` | read | Days carried through months and years; seconds into hour, minute, second, returning whole days. |
| `0x2C70E8` | `clock_update` | read | The timer object (`[gp−0x848]`: `+0x18` ticks, `+0x10` per second) since `+0x20`; with a second or more, the seconds added and `+0x20` = now (the fraction is dropped each time). |
| `0x2C73E8` | `huff_decode_body` | partly read | EA's Huffman codex decoder behind `huff_decode` (`0x2C82C8`, [network.md](network.md)): parses a big-endian header with flag 0x100 and decodes; identified (PLAN.md §2: decompression is identified, not read line by line). Its only users are the snapshot streams, not the riding game. |

## What other docs have wrong

- [worldpainter.md](worldpainter.md), *Other code in the range* and *Functions*:
  - `0x2BC228`–`0x2BC418` are not shared default methods but the null getters: one getter slot per value of every class, a class overriding its own. `0x2C1180`–`0x2C13A8` are not a second set in the base vtable but the classes' own getters (one pointer to a current value each; only `0x2C1180` and the destructor `0x2C1188` are the base's).
  - `0x2BAE28` is the light-set name compare (Lighting's equality), not a colour compare, and the stream's set-up (`0x3A61D8`) calls `0x2BAE58`, the manager's constructor.
  - `0x2B4100` is `song_loop_bank_load` and `0x2B4348` `song_loop_bank_tick` ([sound.md](sound.md)), not a path builder and a stream start; `0x2B4290` starts a (never run) beat timer.
  - `0x2BA3D8` is pointed at by two base vtables (the crowd's `0x483168`, `MIDIBANKS`' `0x4833B8`), though nothing reaches it.
  - The generic *blend* is written current + (target − current) × f²; the code computes f² × record + (1 − f²) × current, which rounds differently in floats (its rows for the tint and the camera have it right).
  - `0x2C1F38`/`0x2C1F90` convert to and from Shift-JIS (for `icon.sys`), not plain 16-bit characters.
  - `0x2C2C40` is `surfaces_build` ([effects.md](effects.md)), not a float table of this area; `0x2C6BC0` loads a `LOCT` string table, not the locale's settings; `0x2C6CA0`/`0x2C6D60` have no callers.
- Device slots here are numbered as in [gameflow.md](gameflow.md), by the word holding the function (a slot is a s16 `this` offset at slot − 4, then the function): `+0x5C` busy is `memcard_busy`, `+0x24C` `memcard_error`, `+0x21C` `memcard_slot_used`, `+0x20C` `memcard_slot_broken`, `+0x6C` `memcard_used_slots` (the count of named slots; gameflow calls it the files the last scan named), `+0x8C` `memcard_newest_slot`.

## For the port

- **The WorldPainter's settings**: the constructors' defaults and the blends read here match what `ssx3_fx` holds (`glow.rs` (1, 1, 1, 1, 1, 0, 0), `sparkle.rs`'s surface 1.0 and its blend f² × record + (1 − f²) × value, `light.rs`'s names and 0.75). Mix and ambience (`audio/race_music.rs`) start at −1 as the game does. Nothing here changes the port.
- **The music**: `music_loop_bank_arm` (`0x2B43F8`) is the switch `music_tick` reads before `song_loop_bank_tick`; the beat timers are dead code and stay out. `music_ms_to_beat` (`0x2B4648`) feeds the camera blocks' beat cut (a NIS camera, not ported).
- **The memory card**: the port's `ssx3_save::Card` and `memcard::Manager` stand in for the manager and this device ([deviations.md](../deviations.md), *The front end*). What a faithful device would need: the save's directory with the file named as the directory, `icon.sys` (layout above) and `ssx1.ico` (73,144 bytes, the size the scan checks), 77 KB on top of the save for the room check, the slot-by-last-digit scan of six slots, the newest-slot rule, and the slot lines (`kT_MEMEmpty`, `kT_MEMFileCorruptPS2`, `kT_MEMNoFreeSpace`, the title). The results' mapping (−2 unformatted, −10002 not a PS2 card) is what gameflow's texts key on.
- The clock (`0x2C6E28`–`0x2C7168`) and the time formats have no callers; `console_config_read` sets the clock, nothing reads it back here.

## Left

None of the 340. `0x2C73E8` stays identified only (a decompressor), and `0x28C158` (outside the range, the listener's beat sound) unread.
