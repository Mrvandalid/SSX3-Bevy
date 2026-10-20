# The program's top: start-up, the 60 Hz tick, the main loop, the modes

From `entry` down to the riders' tick (PLAN.md Phase A, 2026-10-06). The order of the GameModule's tick and the riders' tick is read; most functions they call are not yet (marked so in the table).

## Start-up

`entry` (`0x100008`) is the C start-up: it clears `.sbss` and `.bss` (`0x4A4600`–`0x53EB15`), sets up the main thread and the heap (syscalls 0x3C, 0x3D), runs the library's init (`0x42BF00`), then `main(argc, argv)` (`0x31AA48`) and exit (`0x42C2E8`).

`main` runs the static constructors (`0x40F880`), the system's init (`0x31A878`, which starts the 60 Hz timer, below), allocates the platform object, `PS2ExecutionMan` (0x142C0 bytes; base constructor `0x317180`, vtable `0x48D4D8`), and runs the game manager on it (`game_run`, `0x316A88`). The game manager is a global (gp+0x2AF4, `0x4A5564`).

## The 60 Hz tick

**The game's logic ticks at exactly 60 Hz on PAL as on NTSC: a hardware timer drives it, not the display.**

- **The timer** (`timer_install`, `0x3E46D8`, EA's thread library; the system's init calls it with 60): Timer 1 (`RCNT1`) counts the bus clock (147.456 MHz) through a prescaler (/1, /16 or /256 by the rate) to a target of clock / rate, rounded; at 60 Hz, /256 and 9,600 counts. Its interrupt (`timer_interrupt`, `0x3E49A0`) re-arms the target by the period (`0x4509E0`) and calls up to eight callbacks (the list at `0x4509A8`, added by `timer_add_callback`, `0x3E4640`).
- **The platform's start** (`exec_start`, `0x31A1D8`, its vtable `+0x14`): semaphores, two threads (`0x31A728` at the main thread's priority + 1, `exec_timer_thread` `0x31A6D0` at − 1), and the callback `exec_timer_signal` (`0x31A698`), which signals the semaphore `+0x4034` on each interrupt (unless `+0x4038` is set). The high-priority thread wakes on it and calls `game_timer_tick` (`0x317070`, through `0x317228`).
- **`game_timer_tick`**: the manager's `+0x18` counts the interrupts; its accumulator `+0x28` gains the step `+0x24` (1.0); for each whole unit crossed, the manager's `+0x3C` (`game_sample_input`, `0x227FA0`) samples the input devices into the pad cache (`padcache_sample`, `0x326650`); then the platform's `+0x2C`.
- **The pad cache** (`PadCache`, 0x2EFC bytes, `padcache_new` `0x3264F0`): a ring of 30 slots of 400 bytes (100 for each of up to four devices: `+0x2EE8` their count, `+0x2EEC` the devices), `+0x2EE0` the read index, `+0x2EE4` the write index. `padcache_take` (`0x326610`) moves the read index to the next sample, or says there is none; `padcache_drop` (`0x326728`) skips to the newest and returns how many waited.

So a logic tick is one sample in the pad cache: 60 a second, whatever the display shows. The display waits on its own semaphore (`exec_wait_frame`, below).

## The game manager and the main loop

The base class (`0x3169F8`, vtable `0x48D558`, abstract: its `+0x1C`–`+0x3C` are the pure-virtual stub `0x411120`) and SSX's (`ssx_game_manager_new` `0x226878`, vtable `0x47D418`: `+0x1C` init `0x226948`, `+0x24` shutdown `0x228008`, `+0x2C` reset `0x227EB0`, `+0x34` tick due `0x227EE0`, `+0x3C` sample `0x227FA0`, `+0x0C` destroy `0x2437C8`).

| Field | |
|---|---|
| `+0x00`, `+0x04` | the current mode, the next |
| `+0x08` | the platform object |
| `+0x10` | the tick rate, 60 |
| `+0x18`, `+0x1C` | timer interrupts counted, ticks run |
| `+0x20` | the most ticks run in one frame, 12 |
| `+0x24`, `+0x28` | the step per interrupt (1.0), its accumulator |
| `+0x2C`, `+0x30` | ticks per drawn frame, smoothed; the smoothing (0.9, gp−0x2F04) |
| `+0x34` | the draw policy: 0 draw after a frame with a tick, 1 only after two (the GameModule sets it, below) |
| `+0x38` | the load's progress (its first float the percentage, 0–100; `0x317258`, `0x3172C8`, `0x317328`; [gameflow.md](gameflow.md)) |
| `+0x58` | the switch phase: 0 running, 1 loading the next mode, 2 switching, 3 quitting |
| `+0x5C` | the vtable |
| `+0x60` | which front end to build (1: the full one; set by `-realfe`) |
| `+0x7C`, `+0x80`, `+0x84` | the FEModule (full, small), the GameModule |
| `+0xA8`, `+0xAC` | the two players' button states (`InputPad`, 0x2A4 bytes) |
| `+0xB0`, `+0xB4` | the two players' inputs; `+0xB8`, `+0xBC` their compiled input maps ([system.md](system.md)) |

**`game_run`** (`0x316A88`): stores the platform and the rate (60), calls the platform's `+0x14` (`exec_start`) with it, then init (`+0x1C`, with argc and argv: the pad cache, the graphics manager, the input maps, the first mode). A boot loop runs until the platform's `+0x54` reports ready: the VU0 context back (`+0x5C`), a yield (`0x3E5510`), the VU0 context saved (`+0x64`), the frame wait (`+0x24`). Then the next mode becomes current and enters (its `+0x2C`), and `main_loop` runs. After it, shutdown (`+0x24`), the platform's `+0x1C`, and the platform destroyed.

**`main_loop`** (`0x316C28`) starts with the manager's reset (`+0x2C`: the samples waiting dropped). Each pass:
1. The VU0 context, a yield, the context saved.
2. The switch, by phase. In phase 0 with a next mode set: the load's progress starts (10.0), the platform loads the next mode (`+0x4C`), and the phase moves to 1. In phase 1, once the platform's `+0x54` says the load is done, the phase moves to 2. In phase 2, once the current mode's `+0x24` lets it go: it leaves (`+0x1C`) and is destroyed, the next becomes current and enters (`+0x2C`), the manager resets, and the phase returns to 0. Phase 3 leaves and destroys the mode, then returns.
3. **The ticks:** while the manager's `+0x34` says a sample waits, it counts the tick. Past 12 in one frame, it resets (dropping the rest) and stops. Otherwise `+0x1C` gains one and the current mode's `+0x34` runs: **the mode's tick**.
4. **The draw** (the mode's `+0x3C`), by the policy: policy 0 draws after one tick or more, policy 1 after two or more. When it draws, the frame's tick count feeds the smoothed rate.
5. The frame wait (the platform's `+0x24`, `exec_wait_frame` `0x31A520`: a semaphore, then the VU0 context).

**The tick test** (`game_tick_due`, `0x227EE0`): with the pad cache and a sample taken, it runs the network's step (`0x2554F8`, online), the USB keyboard's poll (`usbkb_poll` `0x266610`, when one is attached; [network.md](network.md)), and maps both pads' inputs for the tick (`0x320D60` on the button states, from `0x326768` and `0x326790`). The pad cache asks for four devices but gets at most two ([system.md](system.md)).

## The modes

A mode's vtable: `+0x0C` destroy, `+0x14` load, `+0x1C` leave, `+0x24` may leave, `+0x2C` enter, `+0x34` tick, `+0x3C` draw. `game_set_next_mode` (`0x316C20`) stores the next; its 18 callers, by the object each allocates first (its allocation tag):

| Where | Next mode |
|---|---|
| `0x226948` (init) | `PreStartScreen` (`0x232318`): the first |
| `0x232338` | `InitLoadScreen` |
| `0x2324C0` | `StartScreen` |
| `0x232940` | `FELoad` |
| `0x228280` | `FEModule`: the full front end (0xB5AE0 bytes, `0x1A1D20`) when the manager's `+0x60` is set, else a small one (0x238 bytes, `0x17F828`) |
| `0x17B550`, `0x17DB88` (the debug menus, [frontend.md](frontend.md)), `0x18FB28`, `fe_flow_next` `0x1A0868`, `fe_flow_back` `0x1A16F8`, `0x212550`, `0x263A18` (front-end states) | `cPreGameLoadScreen`, `cPreFELoadScreen` |
| `0x230478` | `PreGameLoadScreen`, `PreFELoad` |
| `0x232868` | `cGameLoadScreen` |
| `0x228220` | `GameModule` (0x22C bytes, `gamemodule_new` `0x22E958`, vtable `0x47CB60`) |

So the game runs PreStartScreen, InitLoadScreen, StartScreen, then the front end's load and the front end; a race goes through its loading screens to the GameModule, and back through PreFELoad.

**What moves them on.** The loading screens ask for the next mode from their tick as soon as none is pending (PreStartScreen's, `0x232338`: the load indicator fades in by a step a tick to 1, and InitLoadScreen is asked for); the wait is the manager's phase 1, while the platform loads the next mode. A race starts from the front end's states (`cPreGameLoadScreen`). It ends from the in-game overlays (the pause menu, the results and finish screens: `0x1F7328`, `0x1FB300`, `0x2018F0`, `0x20CD40`, `0x20D5D8`, `0x20DF80`, `0x211AF0`, `0x212550`) through `race_leave` (`0x230478(module, again)`): the race's end (`0x270418`), state 6 (`0x231240`), online and replay clean-up, then PreFELoad back to the front end (again = 0) or PreGameLoadScreen for another race.

## The GameModule

Its vtable: `+0x0C` destroy `0x243710`, `+0x14` load `0x22EBB8`, `+0x1C` leave `0x22FA88`, `+0x24` may leave `0x230E88`, `+0x2C` enter `0x230040`, `+0x34` tick `0x2306A8`, `+0x3C` draw `0x22AFF8`, `+0x44` `0x231338`, `+0x4C` `0x2314C0`. Its constructor builds the race's states: sixteen, numbered 1–16 (the numbers in the constructor are each state's next state); Quick Play runs the load, 10, 1, 2, 3 (the countdown), 4 (racing), 5, 7 and 14 ([gameflow.md](gameflow.md)).

**Its tick** (`gamemodule_tick`, `0x2306A8`), in order, as read; most callees are not followed yet:
1. **The draw policy.** With two players or more it is 1 (draw every second tick). With one, it is 1 when the camera's view record's SkyBox value (`0x2EE128(6)`, the WorldPainter's type 8, [effects.md](effects.md), *The getters*) exceeds 0.9 (`0x49D8B4`), else 0 (read 2026-10-12; not a measured load). The disc's only SkyBox records (location 16's two) hold 0, the setting's default, so with one player it is always 0.
2. The online step (`0x256BB0`), the script engine's file poll (`0x278640`, [loading.md](loading.md)), `0x231D08`.
3. **Streaming:** while a player's view isn't streamed in (`gameviews_streamed_in`, `0x22E910`) or a blocking section load runs (the sections' `+0x1D0`), the race waits: the reader goes unpaced, the world ticks (`0x3A6478`), the views update (`0x22E830`), a blocking load's state step and `section_tick` run, and the tick returns before step 4; otherwise the reader is paced and the world and `section_tick` (`0x22D8C8`) tick before the game's own. Read 2026-10-09: [loading.md](loading.md), *The race waits for the views*; ported in `ssx3_fx::stream::Streaming`.
4. **Pause and overlays:** the game-state word (`0x4A23D0`, with a history at `0x5360E8` indexed by `0x4A23D4`), overlay requests (`0x20AB98` with an id: 0x1D, 0x1E, 0x22), their sounds. The pause opens here (`0x230A24`), before the world: on its tick the tick ends at once (no UI, no state step, no world; read 2026-10-11, [ui.md](ui.md) *The pause in detail*); the port checks it before the race's step (`ssx3-game`'s `hud::pause`) and runs the UI and the state step there too, before the replay's tick (`0x26F1D0`), the script engine's (`hud::engine`) and the world (`hud::tick`; 2026-10-14).
5. **The world, in groups** (the object manager, below). While paused or not racing (state flag 1, or the race's `0x26FFA8`/`0x26CB78` say so), only groups 5 and 3 run (3 unless state flag 4). While racing:
   - group 1 (unless flag 2), 5 and 6;
   - group 1's second pass (`0x354AF0`, unless flag 2);
   - **the riders**: the riders' manager at `+0x0C` (its vtable at `+0xCC`), `+0x1C`: `riders_tick` (below);
   - group 2 (unless flag 0x10) and 3 (unless flag 4);
   - the scripts (`0x308F98` on `+0x30`), the crowds (`crowd_tick` on `+0x38`; `0x343B90` on `+0x3C`, the 3D crowd manager, always empty: no script makes 3D crowds, [scripts.md](scripts.md)), the multi-particles (`0x3576C0` on `+0x40`);
   - objects made this tick join group 1 (`0x354760`).
   Group 4 runs always.
6. For each player, `0x2B7570` (the world triggers for its view).
7. Each rider's controller: `Rider+0x6C0` vtable `+0x9C`.
8. Online (`0x3F3E88`), the front end's async manager (`0x1A3A28`), the overlays (`0x1E14A0`, `0x1F31D0`).

## The object manager and the race's managers

**The object manager** (the global `0x4A5388`; its `+0x04` an array of groups, 0x44 bytes each, a doubly linked list of objects: `+0x04` next, `+0x08` previous, `+0x0C` vtable):
- `0x354A60(group)` runs each object's `+0x14` (its tick).
- `0x354AF0(group)` runs `+0x1C` (a second pass).
- `0x354760(group)` moves the objects made since into the group, in order by their `+0x34` (a priority test); one whose `+0x3C` says it replaces an equal takes that one's place, and the old one is destroyed. Read 2026-10-09: each group is a list between two sentinels (`+0x04`, its next `+0x08` the head; `+0x14`, its previous `+0x1C` the tail); the tick walks it from the head (`0x354970`, `0x3549C0`), the join from the tail back (`0x354998`, `0x3549E8`), placing each pending object after the first whose key (the member's `+0x44`) is at least its own (`+0x34` of vtable `0x491770`, `0x3602C8`), at the head when none is; equal keys replace (`0x360308`). A world object's member (`0x354318`) takes vtable `0x491770` and as its key a serial from `[gp+0x2B08]` (a DeadNode's from `[gp+0x2B0C]`), counted up at each object made; members of vtable `0x4917F0` or the base test nothing (`0x360208`) and join at the head. So group 1 is newest first, whether an object is made outside the tick (at the head) or during it (joined by its serial): its objects tick in descending creation order.
- A managed object is built by `0x354110(object, group)` (vtable `0x491870`, `0x3546D0` adds it: at the head of the group's list, so the newest runs first, or, while the group's flag bit 0 is set, to its pending list at `+0x24`) and destroyed by `0x354190` (`0x354910` takes it out).

**The groups.** Following the group argument through the constructors that pass it on (29 of them), every constant group found:
- **1:** the world objects the script natives make (AnimObject, AnimDelta, AnimCombo, Debounce, Hide, DeadNode and the others in [scripts.md](scripts.md); natives `0x2FAB60`–`0x2FE568`, `0x2D7C20`, `0x347858`, `0x34C748`, `0x3585F0`).
- **2:** `cFlagManager` (`0x34BEF0`), `SnowFall` (`0x2E5648`), a 0x1030-byte object (`0x2F3278`).
- **3:** `VisualEffectsMan` (a wrapper, vtable `0x47CAC0`, around `0x2F0238`), `cCutSceneTransitionMan` (`0x2EA398`), a 0x84-byte object (`0x2E3F50`).
- **4:** `SSXStatsMan` (a wrapper, vtable `0x47C538`, around `0x2D1E28`): it runs paused or not.
- **6:** `AIVisualEffectsMan` (a wrapper, vtable `0x47C5B0`, around `0x2F00B8`).
- **8:** DeadNode's own (not run by the tick).
- **5:** none built with a constant group, and no other way in found: `managed_object_new` (`0x354110`) has nine callers, the GameModule's load's three wrappers (groups 6, 3, 4), the transition, snowfall, cut-scene transition, splash and flag managers, and `typed_member_new` through `object_member_new`, whose callers are `object_base_new` (the 29 constructors above) and `railman_new` (group 1, from `spline_rails_set`'s delay slot at `0x358630`); `managed_load` (a saved object) puts it back in its saved group (checked 2026-10-21). So group 5 is empty.

**The race's managers.** The GameModule's load (`0x22EBB8`) builds, in this order: `Nash` (0xA8 bytes, `0x14DC80`), `DebugFont`, `OcclusionMan`, `World`, `WorldLightMan`, `WScriptMan`, `CrowdMan2d`, `CrowdMan3d`, `MultiParticleMan`, `InstancesMan`, `LoadIndicator`, `BigFile`, `Replay`, `FXLoader`, an object at `0x236F38`, `AI` (0xD0 bytes, `0x1286A0`: the riders' manager, vtable `0x458088` at `+0xCC`: `+0x0C` destroy `0x1287B8`, `+0x14` `0x128818`, `+0x1C` `riders_tick`, `+0x24` `0x1291E0`), `PlaybackMan`, an object at `0x22E3A8`, `MenuSys`, the group-2 and group-3 objects above, `UIEngine`, `OVUISound`, `cOVStateHUD1P` (the HUD), and the three wrappers.

## The riders' tick

`riders_tick` (`0x128AF0`, the riders' manager's `+0x1C`, called in step 5 above) first runs `0x12BB20`, `0x113C20` and `0x10F560`. It then gathers the riders: the players at `+0x40` (count `+0x7C`), the AI at `+0x48` (`+0x80`, when `+0x14`) and others at `+0x5C` (`+0x84`, when `+0x8C`). In split screen (`+0x88`) the players come first, in an order set by the camera.

**Each phase runs for every rider before the next phase starts:**
1. **Begin** (`rider_tick_begin`, `0x120F20`). It clears `+0x3FC` and the shadow flag `+0xAA4`. On one tick in three, staggered by the rider's index (`+0x86C`), it refreshes the instances near the rider (`0x332880` on `Rider+0x860` into `+0x400`, then `0x122088`); on the other ticks (read 2026-10-09) a rider refreshes too when its near set is stale, the removal count it was gathered at (`[+0x860]+4`) no longer the octree's (the GameModule's `+0x20`, its `+0xA0`: an object has left the octree since, by a location's unloading, a sound trigger's removal or a camera trigger's, [world.md](world.md)), or else while the mission recorder (`PlaybackMan`, `+0x34`) records or plays (its `+0x70` 3, `playback_is_recording` `0x1448A8`, or 1), which never happens in retail. A rider driven by its interface (`+0xAC4`) probes the ground through it (`rider_interface_probe`, `0x1242B0`, [nis.md](nis.md)). It resets the anim override (`+0x9D0`–`+0x9DC`, from `0x4FEB20`), `+0xA30` and `+0x5B8`, applies `rider_speed_cap`, and the finish timer `+0x470` gains 1/60 while it runs (≥ 0).
2. **The state machine** (`rider_tick_state`, `0x121068`): the controller (`machine+0xDE8` vtable `+0xC`) fills a 16-byte input, and `rider_state_step` runs the state with it.
3. **The checks** (`rider_tick_checks`, `0x1210B0`). The knock vector `+0x3E0` decays by 0.98 a tick, the wall count `+0x3F0` by 0.956 and `+0x3F4` by 0.97833. **The game's own stuck reset:** past 4.5 on `+0x3F0` (fed by wall hits, `rider_hit_wall`, and instance contacts) the rider goes back to its path (`rider_reset_to_path`, kind 2). In the air (physics mode 1, or tumbling with the machine's `+0x30` = 1), the same happens past 5 on `+0x3F4`, and also, whatever the count, when the landing predictor's state (`+0xAC`) is 1 or 3 (found, or given up) with its time less the time now (`+0x98` − `+0xA0`) over 45 s. (An earlier reading had this as the ground within 45 cm.) Then `rider_meter_tick` and `0x120D90`.
4. `rider_smooth_values` (`0x1211F8`).
5. **The physics** (`0x1216E0` → `rider_physics_step`).
6. Unless interface-driven, the anim controller's time (`0x11EB60` on `+0x300`) and the pose (`rider_pose`).
7. The physics mode's post-step (`phys_post_step`, `0x1114A0`, from `0x121750`: `air_touchdown` in the air, `ground_post_step` on the ground, with the body's collisions and `rider_contact`), so after the pose; then the anim override (what `rider_move` gathered in the post-step) applied to the model when set (`model_translate`, `0x310258` on `+0x780`), then the model's update (`0x310118`).
8. `rider_step_touch_and_tick` (`0x121818`: [scripts.md](scripts.md), event 2).
9. `0x1218D0`: the path's progress (`+0x430` → `+0x434`, `0x22E0D0`), the controller's `+0x3C` into an effect (`0x2ED1B8` on `+0x460`, `+0x464`), `0x392868` on `machine+0xD30`.
10. `0x121950`: the rider's sounds (`0x2895D0`); when `0x1231A8` allows, `+0x5B4` eases toward the heading of the ground normal's horizontal part; `0x122CF0`.
11. Each rider's effects: eleven objects in the rider's state machine (`*(Rider+0x77C)`, at `+0x3B0` … `+0xD20`; each points back at the rider), stepped by functions in the effects area (`0x2D4930`–`0x2F6240`): the carve wake, sparks and dust, the board's track, boost ribbons, the trick-boost glow, the air ribbon, the AI's anger, a marker beam, the spray, the punch glow and a button code ([effects.md](effects.md)).
12. `0x120E88`: two more effects (`0x2F1730` on `+0x88C`, `0x2ECCA0` on `+0x890`).

Paused (gp−0x6A0 bit 0), only `0x120ED8` runs for each rider: `rider_sync_frame`, and unless interface-driven the anim time and the pose. Then `world_activate` (`0x101B60`), `0x1013A8`, and the tick count at `+0x08`.

The port (`Race::step`) follows the phases as its riding code splits them: every rider's controller first (the AI reading the riders as they stood); then each rider's states and physics (`Board::step`, phases 2's state step, 3, 5 and 7), its instance contact and, in the same post-step, its contacts with the other riders (`rider_contact`: each pair's bump once, in the first one's post-step, every rider's physics done and the later riders' post-steps not yet run; each rider's own punch in its own post-step); then every rider's touches, race pieces, AI path (`rider_ai_path_update`, `Brain::path_update`) and tricks (phase 8) and the race's own book-keeping. The random draws within a phase follow the port's code, not checked against the game's.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x100008` | `entry` | read | The C start-up (above). |
| `0x31AA48` | `main` | read | Static constructors, the system's init, the platform object, `game_run`. |
| `0x31A878` | `system_init` | skim | Calls `timer_install(60)` among other set-up. |
| `0x3E46D8` | `timer_install` | read | Timer 1 at a rate in Hz (default 100), its interrupt handler. EA's library. |
| `0x3E49A0` | `timer_interrupt` | read | Re-arms Timer 1, calls the eight callbacks. |
| `0x3E4640` | `timer_add_callback` | read | Adds a callback to the timer's list, once. |
| `0x31A1D8` | `exec_start` | read | The platform's semaphores, threads and timer callback. |
| `0x31A698` | `exec_timer_signal` | read | The timer callback: signals the tick semaphore. |
| `0x31A6D0` | `exec_timer_thread` | read | Waits on it, calls `game_timer_tick`. |
| `0x317228` | — | read | `game_timer_tick(the manager)`. |
| `0x31A520` | `exec_wait_frame` | read | The frame's semaphore, between the VU0 context's save and restore. |
| `0x31A4A0`, `0x31A4E0` | — | read | The VU0 context restored, saved (`0x31A0E8`, `0x31A030`). |
| `0x317070` | `game_timer_tick` | read | The accumulator; one input sample per whole step. |
| `0x3169F8` | — | read | The game manager's base constructor. |
| `0x226878` | `ssx_game_manager_new` | read | SSX's game manager. |
| `0x226948` | `ssx_game_init` | read | The pad cache, the graphics manager, the input maps, the load indicator, the first mode, the front end's async manager. |
| `0x316A88` | `game_run` | read | Above. |
| `0x316C28` | `main_loop` | read | Above. |
| `0x316C20` | `game_set_next_mode` | read | The next mode. |
| `0x227EE0` | `game_tick_due` | read | A sample waiting: the network, the replay, the input maps. |
| `0x227EB0` | `game_ticks_reset` | read | `padcache_drop`. |
| `0x227FA0` | `game_sample_input` | read | `padcache_sample`. |
| `0x3264F0` | `padcache_new` | skim | The pad cache. |
| `0x326610` | `padcache_take` | read | The next sample, if any. |
| `0x326728` | `padcache_drop` | read | Skips to the newest sample. |
| `0x326650` | `padcache_sample` | read | Each device's state into the ring's next slot. |
| `0x228220` | `game_new_gamemodule` | read | The GameModule as the next mode. |
| `0x228280` | `game_new_femodule` | read | The FEModule (full or small) as the next mode. |
| `0x22E958` | `gamemodule_new` | skim | Its fields and a dozen state objects. |
| `0x230478` | `race_leave` | read | The race's end; back to the front end or another race. |
| `0x232338` | — | read | PreStartScreen's tick: the load indicator fades in; InitLoadScreen next. |
| `0x2306A8` | `gamemodule_tick` | read | Above (the order; callees not followed). |
| `0x128AF0` | `riders_tick` | read | Above (the order; most phases not followed). |
| `0x1216E0` | — | read | `rider_physics_step(rider)`. |
| `0x120F20` | `rider_tick_begin` | read | Phase 1 (above): the near set (`world_collect_near` `0x332880`) and the eight lights (`rider_pick_lights`) refreshed when `game_tick` and `Rider+0x86C` agree modulo 3, or else when the near set's `+4` is not the octree's `+0xA0` (stale), or is and `PlaybackMan`'s `+0x70` is 3 (`playback_is_recording` `0x1448A8`) or 1 (never in retail); `rider_interface_probe` (`0x1242B0`, [nis.md](nis.md)) for an interface-driven rider. The near set's part ported: `Board::tick_begin` from `Race::step` (the octree's removals as `CollisionWorld::removals`, never counted while the port's collision keeps every page). |
| `0x121068` | `rider_tick_state` | read | Phase 2: the controller's input, `rider_state_step`. |
| `0x1210B0` | `rider_tick_checks` | read | Phase 3: the decays and the game's stuck reset. |
| `0x121700`, `0x121728` | — | read | Unless interface-driven: the anim time (`0x11EB60`), `rider_pose`. |
| `0x121750` | — | read | `0x1114A0` on the machine; the anim override to the model. |
| `0x1217F8` | — | read | `0x310118` on the model. |
| `0x1218D0` | `rider_tick_effects` | read | Phase 9 (above): with the location byte `+0x430` set, `+0x434` its record (`0x22E0D0`); the controller's `+0x3C` (vtable) into an effect with `+0x460`, `+0x464` (`0x2ED1B8`) (the ground point, written by `ground_probe`, `air_touchdown`, `rail_step`, `rider_place`); `0x392868` on `machine+0xD30`. Effects only. |
| `0x121950` | — | read | Phase 10 (above): the rider's sounds (`0x2895D0`); when `0x1231A8` allows, `+0x5B4` eases toward the ground's slope angle atan2(\|n_xy\|, n_z) (the difference wrapped to ±π, times a factor); `0x122CF0`. No riding state. |
| `0x120E88`, `0x120ED8` | — | read | Phase 12; the paused step. |
| `0x354A60`, `0x354AF0` | `objects_tick_group`, `objects_tick2_group` | read | The object manager's passes over a group, from its head (the next object taken before each tick). Ported for group 1 (`Runtime::ticking`, newest first). |
| `0x354760` | `objects_join_group` | read | Objects made since join a group, by their serial (above). |
| `0x354970`, `0x3549C0`, `0x354998`, `0x3549E8`, `0x354A10`, `0x354A38` | — | read | The group lists' first and next (and the pending list's). |
| `0x354110`, `0x354190` | `managed_object_new`, `managed_object_delete` | read | A managed object in a group; out of it. |
