# Game flow, second pass: the GameModule's helpers, the sections' queue, the loading modes, the states' saves, the input sync and the handlers

The functions in `0x22C000`–`0x23C000` that [gameflow.md](gameflow.md) left skimmed (round of 2026-10-12): 123 functions, each decompiled or disassembled from the ELF, gp words resolved, callers found with `code-calls`/`code-refs`. gameflow.md stays the reference for the states, the sections and the handlers; this doc adds what each remaining function does. Five were already read elsewhere and are left to their docs: `0x22E540` (`gameviews_split_update`) and `0x23AB60`, `0x23AF80` ([multiplayer.md](multiplayer.md)), `0x233F90`, `0x234868`, `0x234CB8` ([replays.md](replays.md)), though their rows below complete gameflow.md's.

## The GameModule's draw and teardown

**The views and the 2D pass** (`gamemodule_draw_views_2d`, `0x22C820`, from the GameModule's draw `0x22AFF8` after the world's lists). For each view of the GameViewMan (`+0x84`: its `+0x10` views, `+0x14` the view being drawn): the viewport (the graphics manager gp−0x854, its `+0x10D8` vtable `+0xC4`, the view's rectangle at GameViewMan `+0x18` + 16 × view), the camera's projection (`+0xCC`, the camera's first three words) and matrix (`+0x114`, camera `+0x40`), the render state (layer from `+0xF50` by the current buffer; flag bits), and **object group 3** drawn (`objects_draw(objects, 3)`: the effects and transitions). Then once: the whole screen as the viewport (`+0xBC`, the display's width and height), a 640 × 480 orthographic view (`+0xD4`), the identity matrix (`0x4FEBA0`), the DebugFont (`+0x24`) scaled to its `+0x30`, `+0x34` × 0.8 (gp−0x51DC) with white colours; then the script engine's draw (gp−0x84C, the cinematics' letterbox and fades), the UI engine (`+0x48`: overlays and HUD), the loading text (`+0x94`), the debug menu (`+0xA4`) when it is open (`0x2CBDC0`, `0x2CC078`); the graphics manager's `+0x7C` (black) and `+0xA4` with gp+0x124C cleared for the call; **the audio's tick** (`audio_tick(+0xAC × 1/60, …, 1)`: the ticks run since the last draw, then `+0xAC` = 0) and the world triggers' instances (`wtrig_instances_update`).

**`world_draw_object_groups`** (`0x230630`, from the same draw): object groups 1, 5, 6, 2, 3, 4 in that order (the table `0x4424D8`).

**The leave** (`gamemodule_leave`, `0x22FA88`, vtable `+0x1C`): the back end's mode 0; in Multiplayer with both `0x534530` and `0x534534` set, **the two riders' trick statistics** (`Rider+0x790`'s block `+0xFC`, 0xAC bytes) copied to `0x534860` and `0x53490C`, the player of `0x534538` first, and the back end's interface 7 told (its vtable `+0x0C`); the camera triggers reset; the graphics manager's `+0x9C`; the front end's async loads dropped; the script engine's clean-up; then deleted in this order: `UIEngine`, `InputSync`, the cut-scene transitions (off), `SurfPropCache` (cleared, freed), `SkyBox`, the fog particles, the lens effects, the path manager, `Nash`, the debug menu, the object manager (group 1 joined, all deleted), `WScriptMan`, the 2D and 3D crowds, `MultiParticleMan`, `PlaybackMan`, `InstancesMan`, the camera triggers unloaded, `0x2ECCC8`, `GameViewMan` (`gameviews_destroy`), the riders' manager `AI`, `Replay`, `GenericStreamPause`, `SectionMan`, `FXLoader`, `WorldLightMan`, `World`, `OcclusionMan` (`0x2423F0`), `BigFile` (`0x316610`), the loading text, `DebugFont`, `Nash`'s records; the graphics manager's `+0x38C` and the menu font's texture given back (`+0x194`), `0x369AE8`, the irradiance freed, the game manager's mode cleared, `cWorldSound`, the world triggers reset, the race's audio left and unloaded, the script engine's race leave, the graphics delete queue flushed, **the game-state word's history index (gp−0x69C) 0**, the main loop's `+0x34` 0.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x22C6F8` | `world_draw_object7_list` | read | The type-7 lists (count at the draw context's `+0x78B4`, list `+0x78B8`; `+0x7ABC`, `+0x7AC0`) handed to the effects manager (GameModule `+0x18`, its `+0x04` object's vtable `+0x14`) with flag 0 (unclipped) and 2 (clipped), then its draw (`0x2DBCC0`). |
| `0x22C820` | `gamemodule_draw_views_2d` | read | Above. |
| `0x22FA88` | `gamemodule_leave` | read | Above. |
| `0x2300E0` | `race_scripts_restart` | read | The playback manager's reset (`0x26C7B8`), `wscriptman_reset`, object group 1 joined and groups 1 and 8 cleared, the riders' focus cleared (`focus_clear`, `AI+0xA4`), `slides_free`, `world_reset_instance_flags`, `scripts_start`, `challenges_start`. Only from `gamestate_countdown_enter` when networked: an online race's scripts start again at its countdown. |
| `0x230328` | `race_focus_reset` | read | The riders' focus (`AI+0xA4`) `+0xD0` = −1, when both exist (from `section_tick`). |
| `0x230350` | `race_location_unloaded` | read | `(module, location)`, from `section_tick`: the rails (`railman_unload_location`), the 2D crowd's slots (`crowd_drop_location`), the 3D crowd, the multiparticles, objects of groups 1 and 8 in that location dropped, the focus's location and 0x80 dropped (`focus_drop_location`), the scripts' location (`0x308D08`). Ported for the scripts (2026-10-14: `Scripts::location_unloaded` from `ssx3-game`'s `world/stream.rs`; the rails and focus with the scripts' runtime). |
| `0x230420` | `race_location_loaded` | read | `(…, location)`, from the stream manager (`0x3AA9B8`): when the location's record (12 bytes, gp+0x16E0's list) is in state 2 or more with its data, the script manager makes its table (`0x308880`); nothing runs (`scripts_start` is state 10's and a restart's, and runs the startups of the locations whose script slot is in state 3, linked). Ported 2026-10-14: `Scripts::location_loaded`, `Origin::table`. |
| `0x2305B8` | `replay_menu_close` | read | From `replay_buttons`: `replay_stop`, the debug menu's `0x2CBDE0(…, 1)` and `menusys_pop`, the game-state word popped (index gp−0x69C − 1, the word from the kinds' table `0x4424F0` by the history `0x5360E8`). |
| `0x230630` | `world_draw_object_groups` | read | Above. |
| `0x231270` | `gamemodule_cancel_side_state` | read | A pending side-state request cleared; a running side state ended (its `+0x24`) and `+0x204`, `+0x20C` cleared. No callers. |
| `0x231310` | `gamemodule_go_next` | read | `gamestate_go_next` on the current state, if any (from the finish overlay, `0x1E80E0`). |
| `0x231B40` | `debug_texture_quad` | read | `(…, texture)`: a quad of four vertices with UVs at the corners and colour 0x80 grey, the texture set (`+0xE84`'s `+0x10`) and drawn (`+0x23C`, 4 vertices). No callers. |

## The sections' queue and lookups

The SectionMan (0x1D4 bytes) begins with the request queue: 50 nodes of 8 bytes (`+0x00` the section, `+0x04` the next), `+0x190` 49, `+0x198` the free list, `+0x19C` the queue's head, `+0x1A0` its length. **A request moves a section to the end**: `section_queue_push` removes any node of the same section, then appends a new one at the tail. The free list's last node points at `+0x190` rather than null (harmless with 50 sections).

**The reset** (`sectionman_reset`): every section record's id −1 and state 0 (`0x441D6C`, `0x441D70`, 16 bytes each), `0x44207C` 0; each section's id becomes the index of the world's location (the World's zone list) whose name equals the back end's name for that section (`0x144D38`), **the last match winning**; `+0x1B4`, `+0x1B8`, `+0x1C0`, `+0x1C8`, `+0x1CC` 0, **`+0x1BC` (the event loaded) 22**, `+0x1D0` 1, the queue built, `+0x1C4` 0, `+0x1AC` −1, `+0x1A4`, `+0x1A8` 0.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x22CCD8` | `sectionman_new` | read | `+0x1B0` the GameModule, then the reset. |
| `0x22CD08` | `sectionman_destroy` | read | Frees it with bit 0. |
| `0x22CD30` | `sectionman_reset` | read | Above. |
| `0x22D380` | `section_event_loaded` | read | `(manager, event)`: the event's sections are in (`section_event_in`) and its load was a blocking one (`+0x1C0`). The HUD's 0x80 element draws only then (`0x21F9F8`). |
| `0x22E0B8` | `section_location` | read | A section's location id (`0x441D6C` + 16 × section); from the NIS's handlers (`0x27A3B0`). |
| `0x22E0D0` | `section_by_location` | read | The section whose id is that location, 50 when none. |
| `0x22E170` | `section_irradiance_pick` | read | `(manager, event)`: gp+0x12EC = the irradiance record named by the event's peak: `BPBR1` for events 1, 11, 18; `CPBR1` 2, 9, 12, 19; `DPBR1` 3, 6, 15, 20; `EPBR1` 4, 7, 10, 13, 16, 21; `APBR1` the rest. Only the dead `lightset_from_irradiance` reads it ([render.md](render.md)). |
| `0x22E218` | `section_queue_init` | read | The queue and free list (above). |
| `0x22E268`, `0x22E278` | `section_node_take`, `section_node_give` | read | A node from and back to the free list. |
| `0x22E288` | `section_queue_push` | read | Above (from the three request calls). |
| `0x22E338` | `section_queue_next` | read | The head, or a node's next. |
| `0x22E350` | `section_queue_remove` | read | `(manager, previous, node)`: unlinked, given back, the length − 1. |

## The players' views (GameViewMan)

`+0x00` the cameras made, `+0x04`… the cameras, `+0x0C` the state the split was set for, `+0x10` the views drawn (1 or 2), `+0x14` the view being drawn, `+0x18` + 16 × view the views' rectangles (x, y, width, height). The split (`gameviews_split_update`, [multiplayer.md](multiplayer.md)) puts the cameras' `+0x14` (the far plane) at 20,000 for two views and 30,000 for one (gp−0x51C8, gp−0x51C4).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x22E540` | `gameviews_split_update` | read | [multiplayer.md](multiplayer.md). |
| `0x22E720` | `gameviews_destroy` | read | Each camera deleted (its `+0x90` vtable `+0x0C`, 3), the views 0, freed with bit 0. |
| `0x22E7B8` | `gameviews_restart` | read | For each view's camera, its controller's (`+0xA0`, vtable at `+0x14`) `+0x24`. |
| `0x22E830` | `gameviews_update` | read | For each view's camera, its vtable (`+0x90`) `+0x1C`: the view update. |
| `0x22E8A8`, `0x22E910` | `gameviews_stream_prefetch`, `gameviews_streamed_in` | read | As gameflow.md says: `cam_stream_prefetch` per view; every view's camera `+0xB4` set. |

## The loading modes

The modes' vtable: `+0x0C` destroy, `+0x14` load, `+0x1C` leave, `+0x24` may leave, `+0x2C` enter, `+0x34` tick, `+0x3C` draw (`0x1DC978`, `0x1DC980` the empty leave and enter). **InitLoadScreen** (`0x47D340`) is where the game's resident data load (`ssx_game_load_resident`, [luno-2.md](luno-2.md)): its load runs it. Its tick spins the indicator and fades it (1/12 a tick, gp−0x5194 and gp−0x5190, both 0.083333336), and with no next mode asks for a StartScreen (0x1C bytes, `startscreen_new(…, 2 when its +0x04 is set, else 0)`); may-leave sets `+0x08` (leaving) and says yes at alpha 0. **StartScreen** (`0x47D220`): `+0x0C` its UI engine, `+0x14` ticks, `+0x18` the constructor's argument (`startscreen_load` skips the card check when set). PreStartScreen's tick (`0x232338`) fades the indicator in by gp−0x5198 (1/12) and asks for InitLoadScreen at once (its `+0x04`, `+0x08` 0); InitLoadScreen's (`0x2324C0`) in or, leaving, out by gp−0x5194/−0x5190. Ported 2026-10-14 (`ssx3-game`'s `ui/loadscreen.rs`, `Loading::boot`: the boot's chain to the front end; `game_new_femodule` from the card check's end the next mode, with no FELoad between).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x232318` | `prestart_new` | read | PreStartScreen: vtable `0x47D388`, `+0x04`, `+0x08` 0. |
| `0x2323E0` | `prestart_draw` | read | When the graphics manager allows a frame (`+0x8C`): cleared to black (`+0x7C`), the load indicator, shown (`+0xA4`); true then. |
| `0x232468` | — | read | PreStartScreen's may-leave: yes. |
| `0x232470` | `initload_destroy` | read | The base vtable `0x46D5B0` back, freed with bit 0. |
| `0x2324A0` | `initload_load` | read | `ssx_game_load_resident` on the game manager. |
| `0x2324C0` | `initload_tick` | read | Above. |
| `0x232588` | `initload_draw` | read | As `prestart_draw`. |
| `0x232610` | — | read | InitLoadScreen's may-leave (above). |
| `0x232648`, `0x232650` | — | read | PreGameLoadScreen's and PreFELoad's load: empty. |
| `0x232658`, `0x232670` | `pregameload_new`, `prefeload_new` | read | Vtables `0x47D2F8`, `0x47D2B0`, `+0x04` 0. |
| `0x232688`, `0x2326B8` | `pregameload_destroy`, `prefeload_destroy` | read | The base vtable back, freed with bit 0. |
| `0x2326E8`, `0x232720`, `0x232758`, `0x2327E0`, `0x232868`, `0x232940` | — | read | Their may-leaves, draws and ticks, as gameflow.md (*The loading screens*) reads them. |
| `0x232A18` | `startscreen_new` | read | The mode base, `+0x18` the argument, vtable `0x47D220`, `+0x0C` 0. |
| `0x232B70` | `startscreen_enter` | read | `0x369AC0`, `+0x14` 0, gp+0x124C, gp+0x1500, gp+0x12F0 cleared, the clear colour black. |
| `0x232BD0` | `startscreen_may_leave` | read | `mode_base_may_leave`. |
| `0x232BF0` | `startscreen_tick` | read | The mode base's tick, the UI engine's tick, `+0x14` + 1. |
| `0x232C28` | `startscreen_leave` | read | The graphics manager's `+0x9C`, the UI engine deleted, `0x369AE8`. |
| `0x232C80` | `startscreen_draw` | read | When a frame is allowed: the fade (`mode_fade_draw`), the UI engine unless at full black, shown. |
| `0x2331C0` | `gameloadscreen_leave` | read | The graphics manager's `+0x9C`, the UI engine deleted, the two pictures' textures (`+0x10`, `+0x14`) given back (`+0x194`), `0x369AE8`, the overlay music's sound stopped (`music_overlay_sound_stop(…, 1.0)`). |
| `0x233808` | `feload_leave` | read | The same, with the picture `+0x18` given back too when it isn't −1. |

## The states' leftovers and saves

A state's save writes only its `+0x00` (`gamestate_base_save`); `+0x08` (the overlay's answer) is saved by states 1 and 14 alone. The loads read the same fields in the same order.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2339A8` | `gamestate_request_side` | read | `gamemodule_request_side_state` on the GameModule (gp−0x4A8). No callers. |
| `0x233A60` | — | read | State 6's leave: empty. |
| `0x233A68`, `0x233A88`, `0x233AA8`, `0x233AC8` | — | read | States 6 and 8: save, load (the base's only). |
| `0x233F90`, `0x233FF8` | — | read | State 5: `+0x10`, `+0x14`. |
| `0x234868`, `0x234908` | — | read | State 1: `+0x10`, `+0x14`, `+0x1C`, `+0x08`. |
| `0x234AC0` | `location_handler_call` | read | `(…, hash)`: the location of NewRace's event's own section (`event_own_section_id`), and when the script manager has a handler under that hash there (`0x309AF8`) it is called (`0x309B78`): `StartlightBegin`, `StartgateOpen`. |
| `0x234CB8`, `0x234CD8`, `0x234D90`, `0x234DB0` | — | read | States 3 and 4: the base's only. |
| `0x235868`, `0x2358F0` | — | read | State 10: `+0x10`, `+0x14`, `+0x18`. |
| `0x235DF8` | `gamestate_retry_leave` | read | State 13's leave: the loading text's bit 3 cleared (`loadtext_hide`). |
| `0x235E20`, `0x235EA8` | — | read | State 13: `+0x10`, `+0x14`, `+0x18`. |
| `0x2360A0`, `0x2360C0` | — | read | State 15: the base's only. |
| `0x236600`, `0x2366A0` | — | read | State 14: `+0x10`, `+0x14`, `+0x08`, `+0x18`. |
| `0x2369C8` | — | read | State 11's leave: empty. |
| `0x2369D0`, `0x2369F0`, `0x236A48`, `0x236A68`, `0x236C38`, `0x236C58`, `0x236DA0`, `0x236DC0`, `0x236E80`, `0x236EA0` | — | read | States 11, 9, 2, 7, 12: the base's only. |
| `0x236E68` | — | read | State 12's leave: the riders' manager's `+0x8C` = 0 (its enter set 1). |

## Online play's input sync

[network.md](network.md) (*Lockstep input*) has the scheme; per function:

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x236F38` | `inputsync_new` | read | `(this, n, hold, …)`: the lead `+0x00` = n × hold, the ring `+0x04` = ⌊60 / hold⌋ × hold, `+0x08` the hold, `+0x0C` and the pad count `+0x10` 0. |
| `0x236F78` | `inputsync_destroy` | read | Each pad's ring, synced pad and synced input freed; itself with bit 0. |
| `0x237018` | `inputsync_add_local` | read | `(this, Input)`: the next pad record (24 bytes at `+0x14`): a ring of samples (100 bytes each, tag `InputSamples`, each's count 24 and zeros), read 0, **written = the lead** (the ring starts with lead neutral samples: the delay), the local pad state (the Input's `+0x00`), a synced pad (0x2A4 bytes, `SyncedPad`) and its `SyncedInput` with the Input's map. |
| `0x237158` | `inputsync_add_remote` | read | The same with no local pad and the map given. |
| `0x237290` | `inputsync_step` | read | Once the session's step (gp−0x21C `+0x70`) is past 13, per pad. A local pad: while written − read < lead + 1 − hold, every hold-th tick (`+0x0C`, counted on those ticks only) the pad's count and each input's first word (28-byte inputs) sent (`inputsync_send_local`) and pushed hold times; then the lead = max(2, ⌊latency / tick period⌋) × hold (`gamecomm_latency`, the game manager's `+0x14`), capped at the ring. A remote pad, connected (session `+0x40` set, `+0x04` clear, `+0x00` set): while written − read < ring + 1 − hold, a 28-byte packet from channel 0 unpacked and pushed hold times, until none; not connected: neutral samples (count 24, zeros) pushed until full. |
| `0x237820` | — | read | Empty. |
| `0x237828` | `inputsync_ready` | read | The session's step past 13, neither pause flag (`+0x3F8` set or `+0x3FC` > 0), and no pad's ring empty. |
| `0x2378A0` | `inputsync_take` | read | When ready: each pad's next sample into its synced pad (`inputpad_update(pad, count, values)`), read + 1; true. |
| `0x237970` | `inputsync_send_local` | read | Packs the sample, unpacks the packet back over it (both consoles use the quantised values), and when connected sends it on channel 0. |
| `0x237A00` | `inputsync_pack` | read | A count byte, three mask bytes (bit i: input i non-zero after quantising), then a byte per non-zero input: ⌊value × 255⌋'s low byte (a negative value wraps); the length 4 + the bytes. |
| `0x237AC0` | `inputsync_unpack` | read | The count, the 24 values cleared, then each masked input = byte × 1/255 (gp−0x5168, 0.003921569). |

## The game-mode manager and the handlers

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x237FC0` | `gamemode_man_delete` | read | Each of the ten handlers (`0x536068`) deleted (vtable `+0x0C`, 3; the slots left as they are), the manager freed, gp−0x4A4 cleared. From `ssx_game_shutdown`. |
| `0x238220` | `gamemode_repeat_heat` | read | `+0x70` = `+0x74`: the next set-up repeats the last heat (from the restart dialogs). |
| `0x2384A8`, `0x238778` | `gamemode_man_save`, `gamemode_man_load` | read | No references. The handler number `+0x04`, the heat `+0x00`, the type `+0x08`, `+0x10`, `+0x14`, the characters `+0x18`–`+0x3F`, `+0x68`–`+0x70`, the places (`0x536130`), `0x536108`, `+0x78`–`+0x80`, the results (`0x536040`), `+0x84`–`+0x9C`, then the handler's `+0x54` (load `+0x5C`). |
| `0x2397C0` | — | read | Handler 0's `+0x34`, the checkpoint (`gamemode_checkpoint(manager, slot, seconds)`, from `trick_checkpoint`): **in Slope Style (type 1) the time limit `+0x78` grows by seconds × 60**, and it says no (no message) when the new limit is still below the riders' manager's tick (`+0x08`); other types yes. |
| `0x239BF0`, `0x239C28` | `gmhandler_trick_save`, `gmhandler_trick_load` | read | Handler 0's `+0x54`, `+0x5C`: its 0xA0 bytes from `+0x04`. |
| `0x239C60` | `gmhandler_mptrick_setup` | read | Handler 9's set-up (Multiplayer trick events): `+0x68`, `+0x6C` −1, `+0x88` 1, `+0x74` 3, `+0x98` 1, the heat and `+0x70` 3, `+0x80`, `+0x84`, `+0x90`, `+0x94`, `+0x9C`, `+0x10`, `+0x14`, `+0x7C`, `+0x8C` 0, **the limit `+0x78` = the event's time (`newrace_event_time`) × 60**, the characters −1, the results cleared (`+0x24`), the two players' characters (`+0x18`, `+0x1C`) and overrides (`+0x40`, `+0x44`, NewPlayer's byte `+0x12`), the two checkpoint counters 0. |
| `0x239DA0` | `gmhandler_mptrick_results` | read | `+0x44`, a rider's results: its score (the trick statistics' `+0x9C`) to `0x536040`, or 0 and the DNF flag with `Rider+0x480`; at `race_over` the event done (`+0x9C`, `+0x84` 1), the scores ranked for 2 riders, and a rider not first gets `Rider+0x100` = 0. |
| `0x239F48` | — | read | Handler 9's `+0x34` (not a Ghidra function): the slot's checkpoint count + 1; only a player now strictly ahead of the other passes; in Slope Style, no when the limit is already below the tick, else the limit + seconds × 60. |
| `0x23AAE8` | — | read | Handler 1's `+0x3C`: empty. |
| `0x23AAF0`, `0x23AB28` | `gmhandler_heats_save`, `gmhandler_heats_load` | read | Handler 1's whole 0xD0 bytes (its vtable word included). |
| `0x23AB60`, `0x23AF80` | `gmhandler_mp_setup`, `gmhandler_mp_seat` | read | [multiplayer.md](multiplayer.md). |
| `0x23AF10`, `0x23AF48` | `gmhandler_mp_save`, `gmhandler_mp_load` | read | Handler 8's 0x2C bytes. |

## Corrections to other files

- [gameflow.md](gameflow.md): `0x2300E0` isn't a countdown sync but the scripts' and objects' restart an online countdown runs; `0x230630` draws six object groups; `0x22C820` is the views' and 2D pass of the GameModule's draw, not draw-list code; `0x22CD30` sets the event loaded to 22.
- [network.md](network.md): in `inputsync_step` the lead is re-measured from the channel's latency alone (⌊latency / tick period⌋, at least 2, × hold); the hold's 1/60 term isn't added there (it may be inside `gamecomm_latency`, not read).

## For the port

- **Slope Style's checkpoints add time** (handler 0's `+0x34`, `0x2397C0`): ported 2026-10-12. `track_project` (`0x112FB0`) walks the path manager's pairs (`+0x18`: seconds, distance to the finish; `Course::checkpoint_times`) as the least distance falls (`Tracking::passed`), `rider_checkpoint` (`0x10E558`) and `trick_checkpoint` (`0x1194C0`) for a human player in a slope style without race rule 9, the handler's sum and its answer (`Race::step`), message 0x29 for 2.5 s (`Tricks::checkpoint`). Only locations 11, 35 and 48 (the slope style courses) have pairs: (60 s, 1,764.6 m) and (60 s, 754.0 m); (90 s, 1,795.1 m) and (60 s, 858.0 m); (70 s, 1,349.6 m) and (60 s, 654.0 m). Multiplayer's answer is handler 9's (`0x239F48`, with two human players: `Race::checkpoint_counts`). Not ported: the announcer's line (`arcade_checkpoint_line`) and `Rider+0xE8` (no reader).
- **The section queue** (`ssx3_fx::stream::Sections::queue`): ported 2026-10-12 as the game has it: a re-requested section moves to the end, the section ids are the last matching location, and the event loaded starts at 22 (`stream::NO_EVENT`), which `section_enter_event` now reads (`Flow::enter_event`'s `loaded`, the section manager's rather than NewRace's event).
- The audio ticks in the draw with the ticks since the last draw × 1/60 s; the port's audio runs per frame.
- `ssx3_hud::flow` keeps one set of state fields ([replays.md](replays.md)); the states' saves above list what the game keeps per state.
