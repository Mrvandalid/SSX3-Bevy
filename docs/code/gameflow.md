# Game flow, saves and the Luno VM's set-up

How a race is loaded, started, run, finished and left; the screens between the front end and a race; the memory card and what a save holds; and what sets the Luno VM up (PLAN.md Phase A, first pass, 2026-10-06). Areas: `gameflow` (`0x22C000`–`0x23C000`), `saves` (`0x23C000`–`0x248000`) and `luno` (`0x220000`–`0x22C000`). Read in full: the GameModule's state machine and its sixteen states, the race's load, the countdown, the finish, the game-mode handlers' selection, the sections streamed per event, the save files' names and layouts, the memory card manager's entry points and messages. Skimmed: the memory card's per-state steps, the handlers' own results, online play, the loading screens' UI.

The front end's screens that decide *when* to save or load (the boot's card check `cFEStateMemCard` `0x186A78`, the profile screens `0x18DED8`, `0x18FDC8`, the in-game save overlays `0x1D54D0`–`0x1D8E28`, the autosave overlay beside `122Autosave`) are in `ui-screens` and are not read here: this file describes the service they call.

## The GameModule

The race mode (tag `GameModule`, 0x22C bytes, `gamemodule_new` `0x22E958`, vtable `0x47CB60`; [main.md](main.md) has its tick). It derives from the mode base (below; `+0x04` its fade, `+0x08` leaving). The global gp−0x4A8 (`0x4A25C8`) points at it once loaded; `[gp−0x848]+0x84` reaches it through the game manager.

| Field | |
|---|---|
| `+0x0C` | `AI`: the riders' manager (`0x1286A0`; its vtable at `+0xCC`) |
| `+0x10` | `World` (`0x3A61D8`) |
| `+0x14` | `SkyBox` (`0x353588`) |
| `+0x18`, `+0x1C` | the fog particles (`cPS2FogParticleMan`, 0x3010 bytes), the lens effects |
| `+0x20` | `Nash` (0xA8 bytes) |
| `+0x24` | `DebugFont` (`data/fonts/debugfnt.sfn`) |
| `+0x28` | `Replay` (0x688 bytes, `0x26ECE0`); its first word is its state: 0 or 10 and up when no replay plays (what [ui.md](ui.md) reads as the start sequence being over): 15 built, 10 loaded or reset, 11 and 12 starting, 0 recording, 13 the recording closed at the finish, 14 and 15 idle; the lightning's flag follows it ([render.md](render.md), *Lightning*) |
| `+0x2C` | `FXLoader` (the particle textures) |
| `+0x30` | `WScriptMan` ([scripts.md](scripts.md)) |
| `+0x34` | `PlaybackMan` (0x7C bytes) |
| `+0x38`, `+0x3C`, `+0x40` | `CrowdMan2d`, `CrowdMan3d`, `MultiParticleMan` |
| `+0x44` | `SurfPropCache` (0xD10 bytes) |
| `+0x48` | `UIEngine` (`data/ui/ov`; [ui.md](ui.md)) |
| `+0x4C` | `cWorldSound` (the world triggers' views) |
| `+0x50`, `+0x54`, `+0x58` | the wrappers of `AIVisualEffectsMan` (group 6), `VisualEffectsMan` (3), `SSXStatsMan` (4) |
| `+0x5C`, `+0x60` | two `cTransitionMan` (`transition_new(3, i)`) |
| `+0x64` | `cCutSceneTransitionMan` |
| `+0x68`, `+0x6C` | two `cSplashManager` |
| `+0x70`, `+0x74` | `cFlagManager`, `SnowFall` (group 2) |
| `+0x78` | `SectionMan` (below) |
| `+0x7C` | `InputSync` (online only) |
| `+0x84` | `GameViewMan` (the players' views, `cam_list_players_new`) |
| `+0x88` | `InstancesMan` (128, 64) |
| `+0x8C`, `+0x90` | `OcclusionMan`, `WorldLightMan` |
| `+0x94` | the loading text (tag `LoadIndicator`, 0x10 bytes, `0x1F3108`; [ui.md](ui.md)): bits set and cleared by the states (`0x1F3708`, `0x1F3720`: 0 by transport, 2 during an event's intro, 3 at a retry, 4 at the finish), presumably the reasons to show it |
| `+0x98` | `GenericStreamPause` (`0x242BE8`) |
| `+0xA4` | `MenuSys` (the debug menu, `0x2CBD40`) |
| `+0xA8` | `BigFile` (the world's `.big`) |
| `+0x1FC`–`+0x21C` | the state machine (below) |
| `+0x220` | the menu font (`data/fonts/menu.ssh`) |
| `+0x224`, `+0x228` | the unplugged pads' mask, the pausing pad ([ui.md](ui.md)) |

Its vtable: `+0x0C` destroy `0x243710`, `+0x14` load (`gamemodule_load` `0x22EBB8`), `+0x1C` leave (`gamemodule_leave` `0x22FA88`), `+0x24` may leave (`gamemodule_may_leave` `0x230E88`: `GenericStreamPause` idle and the mode base's fade done), `+0x2C` enter (`gamemodule_enter` `0x230040`), `+0x34` tick (`gamemodule_tick`), `+0x3C` draw (`0x22AFF8`), `+0x44` save and `+0x4C` load its state to the game's saved state (`gamemodule_save_state` `0x231338`, `gamemodule_load_state` `0x2314C0`: the flag and snow managers, the state numbers `+0x214`, `+0x218`, `+0x210`, `+0x21C`, then each state's own fields).

## The race's load (`gamemodule_load`, `0x22EBB8`)

In order (the load's progress, the game manager's `+0x38`, gets the targets 43.5 at the start, 55 after the riders' manager, 93 after the menu font and 99 before the UI, `0x317278`, at a rate of 13.2 set first, `0x317258`):
1. The front end's resources dropped, the NIS manager's set-up (`0x278080`; the scripted camera sequences: intro flybys, finish cameras, the back country's intros; gp−0x84C), `Nash` (its 2 × 2 × 2 records of 20 bytes cleared), `DebugFont`, the outfits (`0x14BD98`), **the object manager** (9 groups, `objects_new`), the race's camera triggers cleared, `GenericStreamPause`, `OcclusionMan`, `World`, `WorldLightMan`, `WScriptMan`, the crowds, `MultiParticleMan`, `InstancesMan`, the irradiance (`irradiance_load`), `LoadIndicator`, `BigFile`.
2. **The world** (`gamemodule_load_world`, `0x22F6A0`): its file is `data/worlds/` + the event's code (event record `+0x34`, e.g. `ARA1`) + `.big`, or the event's world (`+0x44`, `BAM`) when gp−0x1F38 is set; the `BigFile` opens it and the `World` loads from it (`0x3A6630`). Then `SkyBox`, `SectionMan`, `SurfPropCache`, `cWorldSound`; **the event's sections are loaded and the load waits for them** (`section_load_event(…, event, 0)`, then `section_tick`, the world's stream step `0x3A6478` and a yield, until `0x22D268` says all are in); the camera triggers from `data/worlds/` + code + `.cam` ([camera.md](camera.md)); the fog particles, the lens effects, the effects' views.
3. `Replay`, `FXLoader` (ported: the effects' art, `ssx3-game`'s `world::RaceLoadEffects`, as the load's riding stage begins). Offline, **the race's random generator is seeded from a draw of `rand_clock`** (`0x22EFD8`: `0x317518`, the clock's state `0x4FEA18`, not the game's `rand`; `race_rng_seed`, below); online, `InputSync` is built with the hold (2 or 3 ticks) and a lead of (⌊(latency + hold/60) × 60⌋ + 2) × hold samples ([network.md](network.md)).
4. `AI` (the riders' manager) and its `+0x14`, `PlaybackMan`, the replay's `0x26EEA8`.
5. **Watching a saved replay** (gp−0x1EC8 set; [ui.md](ui.md)'s replay menu): the riders are placed at once (the race setup through `gamemode_select`, the replay's recorded start from the save buffer `0x152740`), the load stepping the placement until `0x12A180` says done; the replay reads its data (`0x270C20`, `0x271480`, `0x270C40`).
6. `GameViewMan` (one view per human; networked, one, given the second player's rider when `0x534538` is 0), `MenuSys`, the menu font, the transitions and splashes, `cCutSceneTransitionMan`, `cFlagManager`, `SnowFall`, the audio's load (`0x285FD0`; ported: the sounds, music and speech, `world::RaceLoadAudio`, as the load's last stage begins, after the 93 % target and before the 99 %), `UIEngine` (`data/ui/ov`, its input `OVUIInput`, `OVUISound`), and the HUD (`cOVStateHUD1P`) as a resident state.
7. **The first state.** The machine's fields are cleared and gp−0x4A8 set. Watching a replay: state 16. Otherwise state 10's start sequence runs as the side state (`gamemodule_request_side_state(10)`), stepped by the load itself (`gamemodule_state_step` `0x230F30` and `0x3E4F80(0)`, `RotateThreadReadyQueue` at the load thread's priority: a yield to its peers, no wait for a frame, so its steps, the back country's 180 among them, take none; re-read 2026-10-20) until it is done (`gamemodule_side_state_done`); online, `0x258188`; then state 10.
8. The three effect wrappers (groups 6, 3, 4).

`gamemodule_enter` (`0x230040`) releases the front end's resources, resets the load indicator, the NIS manager, the graphics manager (two virtual calls), `0x369AC0`, the world (`0x3A6330`), the world triggers (`wtrig_reset`), and runs `audio_race_enter`.

## The game states

### The machine (`gamemodule_state_step`, `0x230F30`)

Sixteen state objects are embedded in the GameModule, numbered 1–16. Each is at least 0x10 bytes:

| Field | |
|---|---|
| `+0x00` | **the next state** (what `gamestate_go_next`, `0x233978`, asks for; 0 none), set by the constructor and changed by the state |
| `+0x04` | the parameter passed to the next state's enter: 0 from the constructors, written only by state 10's enter (`0x235554`: 1 for World Circuit's back country, else 0), so every other state asks for its next with 0 (read 2026-10-10: the stores to `+0x04` in the states' code, `0x233900`–`0x237000`). Ported: `ssx3_hud::flow` (`next_param`) |
| `+0x08` | a flag the state waits on (set from outside: the overlays) |
| `+0x0C` | the vtable (base `0x47D138`) |
| `+0x10`… | the state's own (phases, timers) |

Its vtable: `+0x0C` destroy, `+0x14` side begin, `+0x1C` side tick, `+0x24` side end, `+0x2C` **enter** (with the parameter), `+0x34` **tick**, `+0x3C` **leave**, `+0x44` side done (the base: empty methods, `+0x44` true). (main.md's "ids 3–11" in the constructor are these next-state fields, not ids.)

The GameModule's fields: `+0x1FC` the previous state's object, `+0x200` the current's, `+0x204` the side state's, `+0x208` a side state requested, `+0x20C` the side state's number, `+0x210` a state requested, `+0x214` the current number, `+0x218` the previous, `+0x21C` the requested parameter.

**A request** (`gamemodule_set_state(module, state, parameter, now)`, `0x231240`, 22 callers) stores the state and parameter; with `now` it steps at once.

**The step**, from the GameModule's tick (three places) and the load:
1. Nothing offline while a pad is unplugged (`+0x224`), nor while the game-state word has bit 0x20.
2. The current state ticks (`+0x34`), except state 3 with a request pending.
3. A requested side state becomes the side state (`+0x204`, `+0x20C`) and its side begin runs; a side state ticks every step (`+0x1C`).
4. With a request: the current state leaves (`+0x3C`), it becomes the previous, the requested becomes current, the request is cleared; a side state that is now the current state stops being the side state; the views are told (`0x22E540`), and the new state enters (`+0x2C`) with the parameter.

So a state's enter runs in the same step as the old state's leave, and its first tick in the next step.

### The states

| # | Object | Vtable | Next | What |
|---|---|---|---|---|
| 1 | `+0xB0` | `0x47CF80` | 2 | **an event's set-up**: the riders placed, the intro flyby |
| 2 | `+0xD0` | `0x47CCC0` | 3 | **the pre-race screen** (`40race_pre` …) |
| 3 | `+0xE0` | `0x47CF28` | 4 | **the countdown** |
| 4 | `+0xF0` | `0x47CED0` | 5 | **racing** (or free riding) |
| 5 | `+0x100` | `0x47D030` | 7 | **the finish** |
| 6 | `+0x118` | `0x47D0E0` | 8 | a restart: state 10 at once (`race_leave`) |
| 7 | `+0x128` | `0x47CC68` | 8 | **the results screens** |
| 8 | `+0x138` | `0x47D088` | 11 | nothing (no request for it found) |
| 9 | `+0x148` | `0x47CFD8` | 10 | nothing but its leave (no request for it found) |
| 10 | `+0x158` | `0x47CE78` | 4 | **the start**: scripts reset, the event's set-up; its side sequence places the riders |
| 11 | `+0x178` | `0x47CD18` | 10 | free ride while an event's area streams in |
| 12 | `+0x18C` | `0x47CC10` | 7 | the finish camera (a NIS) |
| 13 | `+0x19C` | `0x47CE20` | 1 (parameter 3) | **retry**: back to the start line |
| 14 | `+0x1B8` | `0x47CD70` | 4 | **after the results**: the lodge or the transport map |
| 15 | `+0x1DC` | `0x47CDC8` | 10 | **transport**: the player moved to another event's start |
| 16 | `+0x1EC` | `0x47CBB8` | 4 | watching a replay |

**What moves them.** Quick Play or Multiplayer: the load → 10 → 1 → 2 → 3 → 4 → 5 → (12) → 7 → 14 → … A retry from the results ([ui.md](ui.md) `ov_yesno_event`, `ov_after_close`) → 13 → 1; the pause menu's Restart goes straight to 1 with parameter 2 (`race_restart_in_place`, [ui.md](ui.md)). Giving up or quitting leaves the mode (`race_leave` → 6, [main.md](main.md)). **World Circuit** rides the mountain in free ride: the load → 10 → 4; riding into an event's start volume (`RaceRideState`, native 67) runs `section_enter_event` (`0x22D6B8`), which turns the race setup into that event (2 race, 3 slope style, 4 big air, 5 half pipe, 6 the rival time challenge) and requests 1 with parameter 1; the event's sections arrive through native 68 (`section_stream_event`). A back-country event (events 14–16) instead goes through 11, with state 10's start sequence as the side state (`section_event_ready`, `0x22DF40`). The session menu's transport (`38session`, `0x208C70`) requests 15.

**State 1, an event's set-up** (`gamestate_setup_enter` `0x2340A8`, `gamestate_setup_tick` `0x234288`, `gamestate_setup_leave` `0x234628`). Enter: the riders' phase PreRace, the loading text's bit 0 cleared, the back end's mode 0, the replay reset (`0x26EF50`), **the AI count written into the race setup** (the game mode's rider count − the humans) and each AI slot's character from the game mode's list, both committed; with parameter 1 (outside free ride) or 2 channel 0 is stopped, the race's intro queued (`nis_queue_intro`, `0x27A820`: 0 the set-up's mode's list, 1 with parameter 2 the gate's shot alone) and readied (`0x278DC8`, `0x278C60`; [nis.md](nis.md)). The tick's phases (`+0x1C`; the loading text's bit 2 set while < 3; a sequence paused in state 4 is resumed, `0x278D68`):
- 0: waits while the cinematic playing holds its script for its start transition (`nis_waiting`, `0x278FC0`).
- 1: the NIS mode (`gamestate_setup_nis_mode`); the riders placed: free ride, the Time and Points Challenges (not the rival ones) solo (`0x12AB20`, `0x12AC48`; `+0x10` = 1); World Circuit otherwise `0x128958`, and with no AI riders `0x128998` (0 for a race, else 2) and `+0x8C` = 0; the riders' sub-phases `0x128A48` (0; 1 for races and the Time Challenge; 2 for the rest but free ride).
- 2: waits for the placement (`0x12A180`, stepping `0x1296F8`).
- (Each phase moves on in its own tick and returns, so the set-up takes at least four ticks; the phase is the state's `+0x1C`, re-read 2026-10-09. Outside World Circuit and the solo kinds, phase 1 starts no placing itself; phase 2 waits on the riders' manager (`riders_ready`, stepping `riders_setup_step`).)

**How the riders are placed** (read 2026-10-09). `riders_setup_step` (`0x1296F8`) gives one step of `rider_setup` (`0x11C298`) to the first of the manager's riders (`+0x28`, count `+0x78`) not set up (`rider_ready`, `0x11D640`: `Rider+0x880` = 7), whose last step is `rider_restart`; it loads the riders, and a restart finds them all set up, so phase 2 passes at once. **The players** are set up whole as they are made (`riders_create_players` `0x1298E0` → `rider_setup_run` `0x11C230` with 0: every step, a library wait of 1 between); **the AI riders** (`riders_create_ai`) are left to `riders_setup_step`, stepped by the load (Quick Play's and the start sequence's at the load, no frames) or a tick at a time by state 1's phase 2, the side sequence's phase 3 and the retry's phase 1 (each: `riders_ready` false → one step and return). `rider_setup`'s steps (re-read 2026-10-20): states 0, 1 and 2 in the first call, state 2 starting the first ten reads of the load list (the worn items' part files, then their texture files, each once); each later call takes the reads done and starts up to ten more, returning while any was started; the call that starts none goes to state 3; the next runs 3, 5 and 4; the next 6, 7 and `rider_restart`. With the console's reads done by the next call, 3 + ⌈files / 10⌉ ticks a rider (5 or 6 for the disc's new-career outfits). Ported: `Race::setup_ticks`, `ssx3-game`'s `rider::setup_ticks`, the flow's `Event::RidersSetupStep`; a computer rider not yet set up isn't drawn (`rider_visible` asks `+0x880` = 7: `ssx3-game`'s `ride::set_up`, each rider's ticks in `Ride::setup_each`, 2026-10-21). The placing is `rider_restart` (`0x11D390`, nothing without `+0x880` = 7), which every way in runs for every rider: `race_reset` calls the manager's `+0xCC` vtable `+0x2C` with 3, `riders_restart_in` (`0x129768`: the PreRace state, then `riders_restart(1)`), and state 1's leave does the same outside free ride after its own `riders_restart(0)`; phase 3's and the leave's `riders_restart(0)` (`0x1289F0`) restart only the riders whose `+0x6C0` vtable `+0x4C` says so (`0x140BC8`, the players' and the AI's alike: `Rider+0x874` xor 1, so the AI riders, a player's machine setting `+0x874` to 1), and the leave's `riders_create_ai` (through `0x128958`) makes only the AI riders missing (`0x535604` − `+0x80`). **`riders_restart`** (`0x1297C8`): `0x10F398`, the tick (`+0x08`) 0, with the flag the elapsed ticks (`+0x0C`) 0, the finish countdown −1 and the start's 0, then `rider_restart` for each rider chosen (with a statistic, `0x154AC8`) and the mission rider. **`rider_restart`** places the rider with `rider_paths_start(1)` (`0x112180`): its start record (`pathman_find_start(path manager, 1, Rider+0x86C)`, `0x26B308`: kind 1 and that id, else the first), the record's point (`+0x08`) moved along its direction (`+0x14`) by 90 × the rider's size − 90 cm (`0x115B08`: `rider_size(…, +0x86C)` × 90 − 90, a few cm back for all but the biggest), `rider_place` there with height 0, facing the record's direction, anim 5; then the race line and AI path from the record (`+0x20`, `+0x24`), their projections, the distance to the finish (`+0x4D0`, `+0x4D4`), the AI path's distance along (`+0x4C4`, `+0x4C0`) and the target 796 cm on (`+0x4A0`). The rest of `rider_restart` is in [rider.md](rider.md); it touches none of an AI machine's own fields (its `+0x6C0` vtable `+0x84` is empty, and `ai_reset` runs only as the machine is made). Ported: `ssx3_race::race` (`start_point`, `Racer::at_start`, `Race::restart_riders`, which `Race::new`, `Race::restarted`, the game's set-up and `ride-sim` run; `Brain::restarted` keeps the controller's fields), the start record taken from the course's slots in order (the port's `Course::starts`).
- 3 (`0x234288`, re-read 2026-10-21: `riders_restart(0)` is `0x1289F0`, run outside free ride once the waits pass and on each tick of the solo settling's wait; the phase's end requests the next state, which `gamemodule_set_state`'s step makes current in the same step, so state 2's enter pushes kind 1 before step 5's world and no riders' tick runs between this restart and the countdown): waits for channel 1's status 0, sets the AI on (`+0x8C`, `+0x14` when there are such riders); channel 0 only loaded is started (`nis_play(0, +0x14 == 0, 1)`) and the phase waits; then it waits until channel 0's status is 0 or its first entry is situation 5 (the gate's shot: `0x278E70` = 5); outside free ride `0x1289F0`; for a solo placement waits on `0x12ABD0` and `0x12ACF8` then `0x12B030`, `0x12B000`; phase 4 and the next state. (Ported 2026-10-14: the solo hide and its settling, `Event::RidersHide`, `Event::RidersDelete`, the side sequence's phase 2 likewise, `Event::SidePlace`.) (Re-read 2026-10-14: phase 1's solo placement is kind 4, kind 5 with type ≠ 4 or kind 6 with type ≠ 5; phase 3's `riders_restart(0)` outside free ride runs on every tick it waits, before the settling's check.)

Leave: the NIS's channel 1 stopped; with one view (the GameViewMan's `+0x10` = 1) the stream view of the slot its camera doesn't use off (`0x2347CC`, the zone manager's `+0x240` + 0x50 × (slot = 0); state 10's leave `0x235850` the same; ported 2026-10-14, `Event::OtherViewOff`); races `0x128958`, `0x1289F0`, others `0x128A10` and the replay's `0x26F4E0`; outside free ride the riders' manager `+0x2C`(3) and the AI on; the sub-phases again; **every mission destroyed and the challenges started** (`wscript_lists_clear` `0x308C60`, then `challenges_start` `0x308988`, which makes missions only in free ride with one player and then puts every challenge's objects away, [scripts.md](scripts.md); unconditional, re-read 2026-10-16; ported, `ssx3-game`'s `ui/hud.rs`, `Scripts::clear_missions`); the riders' phase PreRace, **the back end's mode 1** (`BERace`), `0x129160`; outside World Circuit `aggression_decay`; the player's view flag (`+0x250`) cleared.

**State 2, the pre-race screen** (`gamestate_intro_enter` `0x236A88`, `gamestate_intro_tick` `0x236B20`, `gamestate_intro_leave` `0x236B60`). Enter, offline: `ov_open_event_screen(2)` (`0x20A940`) and the game-state word pushed to kind 1 (all frozen but object group 3 and the states); the letterbox off at once (`0x2EA548`; the kind-1 word's flag 8 keeps `scriptengine_tick` from running, so a cinematic stands still under the screen); the back end's mode 0. `ov_open_event_screen(2)`: in free ride none (gp−0x9F4 = 2); watching a replay overlay 17 (the replay menu); a race 8 (`40race_pre`), Multiplayer's other events 21, a challenge (types 4–11) 20, the trick events 9. The tick waits for `+0x08` = 1 (set when that screen closes, not followed), then the next state. Leave: the word popped; `gamestate_intro_end` (`0x236BB0`): the NIS stopped, outside free ride the AI on, `audio_race_sound_reset`. Ported: `ssx3_hud::flow` (`Event::SoundReset` → `RideSounds::race_sound_reset`: the trick, tumble and boost loops; not its takeoff flags, mix or world triggers).

**State 3, the countdown** (`gamestate_countdown_enter` `0x2349A8`, `gamestate_countdown_tick` `0x234B40`). Enter: `+0x8C` = 0; online `0x258440` and, networked, `0x2300E0`; the back end's mode 0; the replay reset and restarted. **Free ride and the Time and Points Challenges (kinds 4–6) have no countdown**: the next state at once. Otherwise the riders' phase Countdown, `0x29C140`, `sound_countdown(3)`, the location's script handler **`StartlightBegin`** (`0x234AC0` with its hash), and every state on the overlay engine's stack closed (`0x39F390`). Tick (nothing while the replay plays back, `0x26FFA8`; nothing in free ride): the countdown is the riders' manager's `+0x1C` (ticks left; it is counted down by the riders' Countdown phase, not read here): at ≤ 0 **`StartgateOpen`**, message 6 to the HUD (`hud`), `sound_go`, `0x28C5E8(120)`, and the next state; then (not returning) whenever the ticks are a multiple of 60 `sound_countdown(ticks / 60)`: 2, 1 and 0, the last in the go's tick (re-read 2026-10-16; the riders' Countdown phase sets 180 as it enters, `0x113D38`, and takes one off each tick while positive, else asks for the Race phase, `0x113D48`; [sound.md](sound.md)).

**State 4, racing** (`gamestate_racing_enter` `0x234CF8`; no tick of its own). Enter: the riders' phase Race, outside free ride the AI on (`+0x14` = 1) and `+0x8C` = 0, **the back end's mode 1**, and (no replay playing) the overlay stack closed (`0x39F390`). The riders' Race phase (`riders_race_phase_tick`, `0x113DB0`) counts the race's ticks (`+0x0C`) and, once `race_over` ([race.md](race.md)), moves the riders to EndRace and requests state 5.

**State 5, the finish** (`gamestate_finish_enter` `0x233B28`, `gamestate_finish_tick` `0x233BB0`, `gamestate_finish_leave` `0x233EE0`). Enter: the replay's `0x26F778`, the overlay stack closed, the NIS stopped; phase `+0x10` = 0 and a timer `+0x14` = **180 ticks**; the loading text's bit 4; online `0x244758` and the session's `+0x90` = 1. Tick: when the timer runs out (and no replay plays back), `0x20CCA8` and, unless in phase 2, message 0 to the `finishov` screen. Phase 0: **waits until every human player's speed (the length of the vector from `Rider+0x6C0` vtable `+0x14`) is at most 277.78** (gp−0x517C; 10 km/h in cm/s), unless a DNF is flagged (`0x5360A8`); then, unless an event's heats continue (not free ride, the game mode's `+0x98` set and `+0x9C` clear), channel 0 is stopped, the finish's cinematic queued (`nis_queue_finish`, `0x27A988`: World Circuit's podium when a human placed in the top three, and its medal's; nothing in Quick Play or Multiplayer, [nis.md](nis.md)) and readied: when it has one (`0x278F70` > 0) the next state becomes 12; races `aggression_decay`; phase 1. Phase 1: when channel 0 isn't loading (`0x278F00` ≠ 1), message 1 to `finishov`, the bit cleared, phase 2. Phase 2: in World Circuit free ride, the next state. Leave (read 2026-10-10): each view's camera controller made anew on its chosen camera, at once (`cam_ctrl_recreate`, [camera.md](camera.md)), phase 2, channel 0 started with its start transition's fade in and not at once (`nis_play(0, 1, 0)`; nothing when the finish queued none, as in Quick Play), the skip's debounce set to 1 (`nis_set_skip_debounce`, `0x278B10`: the engine's `+0x554`), the next state back to 7. Ported: `ssx3_hud::flow` (`Event::CameraRecreate` → `Camera::recreate` in `crate::hud`).

**State 12, the finish's cinematic** (`gamestate_finishcam_enter` `0x236DE0`: a sound, `+0x8C` = 1; `gamestate_finishcam_tick` `0x236E18`: the next state once channel 0's status is 0 or 5). The finish's chase camera, which every race shows, is POST_RACE_1 ([camera.md](camera.md)). Ported (the cinematics' calls of states 10, 1, 2, 5, 7 and 12): `ssx3_hud::flow` through `Cinematics`.

**State 7, the results** (`gamestate_results_enter` `0x236C78`, `gamestate_results_tick` `0x236D38`). Enter: in World Circuit each rider slot's flag cleared (`0x145CB0`), the NIS stopped, `+0x08` = 0, and `ov_open_event_screen(7)`: in free ride none (gp−0x9F4 = 4); with a new record (Score `+0x18` or `+0x1C` ≥ 0) top times (15), networked `0x20A8F8`'s choice; else with rewards to show (`0x158FA0` > 0, or Reward `+0x10`) the reward list (16), else `0x20A8F8`'s choice; outside the challenge types 6–11 `0x2703E0` on the replay; networked, the session's timer 36,000. Tick: once `+0x08` = 1, state 14 with parameter 2.

**State 14, after the results** (`gamestate_transport_enter` `0x236128`, `gamestate_transport_tick` `0x2362F0`). Enter: the mission stopped (`0x30B520`), the riders' phase PreRace, the reward value cleared (`Rider+0x2F8`), `+0x18` = 23 (with parameter 1, gp−0x1F34 and `+0x08` = 1), `+0x14` = the parameter; when `+0x18` is the current event, `0x230170`. Parameter 0: NIS sequences 0x16 and 0x17 on channel 1; 1–3: sequence 0xB (not for 1), and `0x11D390` on the player. Tick, phase 0: once the NIS's channel 1 is in state 0, 4 or 5, parameter 0 opens the lodge overlay (31, `98enterlodge`) and parameter 2 the transport map (33; gp−0xB5C = 3 when the event is past 16 in free ride, else 4), pushing kind 2 on the game-state word; 1 and 3 go straight on. Phase 1 (when `+0x08`): sequence 0x1E, the word popped (not for parameter 1); parameter 0 goes to phase 2; when `+0x18` is the current event and not back country, the Mission interface's `+0x10` = 1 and state 15; otherwise `0x27A588`. Phase 2: parameter 0 goes on (state 4); else waits on the NIS's channel 1 (13/19 set the loading text's bit 0; 14/20 the end), sets the section manager's `+0x1C8` and streams the chosen event (`section_stream_event(…, 7)`), phase 3. The lodge's arrival (0x16: `transport\lodge_arr3`, script 148, 240 frames, on the peaks' filters A–F; 0x17 has none) casts the player: its rider object's role byte 4 is role 3, the players' list (`nis_cast_rider`), though the queue's own cast is −1 (`0x236200`–`0x236210`). As an actor the player is scripted (`rider_reset_for_run`); at the object's end `rider_object_restart` (`0x123B48`) calls `rider_restart`, which in free ride puts it on the event's path start riding off (`rider_reset_to_start`): the point before the lodge, where it rides from after No as after the lodge (checked in PCSX2, 2026-12-13). `gamemodule_tick` step 5 runs `riders_tick` under kind 0, so the others ride on in state 14 (`racers_run`); kind 2 holds them while the question is up. Ported 2026-12-13 (`ui::hud`, after `nis::actors_step`: a racer whose object ended is restarted, `Race::restart_rider`, with your camera; the port had left the rider where the actor stood, in the volume, so No asked again at once, then, riding on, rode into the lodge).

Read again 2026-10-11 (`0x236128`, `0x2362F0`; ported in `ssx3_hud::flow`, `Flow::transport_tick`): the enter's `race_reset` is for `+0x18` equal to NewRace's event record's id (`newrace_event_record`), and the cinematics are queued with `0x278B78` and started with `nis_play(1, …)`: parameter 0 sequences 0x16 (3) and 0x17 (1), started with its fade in; 1–3 sequence 0xB (3; not for 1), readied (`0x278C60`), the player's `rider_restart`, and started with its fade in only for 2. Phase 0 on channel 1's status 0, 4 or 5: 0 opens 0x1F (the lodge), 2 sets the map's mode (gp−0xB5C: 3 when NewRace's event is past 16 and its kind free ride, else 4) and opens 0x21, either pushing the game-state kind 2 and clearing `+0x08`; then phase 1 (1 and 3 at once). Phase 1 once `+0x08`: the skip's debounce 30 (`nis_set_skip_debounce`), the word popped unless parameter 1; parameter 0 phase 2; `+0x18` the event raced: outside the back country phase 3, the Mission interface (interface 10) `+0x10` = 1 and state 15 (not at once); in the back country (and any back-country `+0x18`) World Circuit clears `+0x08`; then `0x27A588(nis, !back country and the event raced not the back country's, 1)` (the transport's cinematic) and phase 2. Phase 2's waits: the situation of channel 1's entry 0 (`0x278E70`): 0xD or 0x13 set the loading text's bit 0 and wait; 0xE or 0x14 first set `+0x08` and `+0x1C` (a tick), then with `+0x08` set clear `+0x1C`, set the section manager's `+0x1C8` and stream the event. Phase 3 does nothing: the section manager's event change moves the game on (read 2026-10-11, *Sections*, *The event change*): `section_stream_event` begins it, its first `section_tick` calls `section_event_ready` (state 11 at once, the setup's event the one streamed, state 10's start sequence as the side state), state 11 streams the arrival and loads the event, and the change's end requests state 10 (`section_change_restart`), whose next is 4 (free ride) outside the back country. No reload: the world stays, only the event's sections change. From a race (its AI riders, heats, a trick event's handler) the change is the same: free ride's start sequence deletes the AI riders in its phase 2 (`0x12B030`, `0x12B000`, the game mode free ride's, its AI count 0); the port hides them at the side sequence's begin and puts them away at its phase 2 once settled (2026-10-14, `Event::RidersHide`, `Event::SidePlace` → `ride::put_away_event`), and state 15 over a race puts them away at once (2026-10-11). The enter's `rider_restart` of the player (parameters 1–3) is ported (`Event::PlayerRestart`, `Race::restart_rider`). Entering an event from its start volume is made in place too (2026-10-11, *Into an event in place*, below). Ported 2026-10-11: `Flow::transport_tick` (the flight queued and waited on, `Event::StreamEvent`), `ssx3_fx::stream::Sections` (the change), `Flow::event_ready`, `Flow::section_restart`, state 11 and the side sequence in `ssx3_hud::flow`, and `ssx3-game`'s `ui/hud.rs` (`in_place`) moving the race to the event's location (`ride::switch_event`).

**State 15's tick** (`gamestate_teleport_tick`, `0x236070`): state 1 with parameter 0, not at once. In free ride state 1 places no riders but goes through (no screen before, no countdown) to state 4. The transport spot is the path manager's kind-2 record with id 1 (`pathman_find_start(…, 2, 1)`): on Snow Jam some 200 m above the start gate's first slot, upstream of its `RaceRideState` volume; the kind-2 records (the file's kind 1, eight on Snow Jam, ids 0–7 along the course) are what the port's `Course::checkpoints` held (`Course::spots`). Ported: `ssx3_hud::flow` (`Event::Teleport`), `ssx3_race::race::Race::reset_to_start`.

**State 15, transport** (`gamestate_teleport_enter` `0x235F30`): the mission stopped, the game mode set to free ride (`gamemode_select(…, 12)`), `0x230170`, the player put at the chosen place (`0x11DE60` with the Mission interface's `+0x10`, kind 2) and `rider_reset_motion`, a fade (`transition_start`, the view's transition manager). Its tick requests state 1 (parameter 0; below).

**State 13, retry** (`gamestate_retry_enter` `0x235978`, `gamestate_retry_tick` `0x235BA0`). Enter: the back end's mode 0, the mission stopped, the game mode's `0x2381B0`, `0x230170`; Time and Points Challenges and Quick Play / Multiplayer skip to phase 3; otherwise the AI count and characters written again, the riders placed (`0x12AB20`, and `0x12AC48` with two AI riders or more), races start the NIS's `0x27A588(1, 0)` (`+0x18` = 1), the intro sequence on channel 0 (3 when the game mode's `+0x98`, else 2), the loading text's bit 3. Tick (counting `+0x14`): phase 0 waits on `0x12ABD0` (then `0x12B030`, `0x12B000` with more than one AI rider in the setup, `0x128958`); phase 1 on the placement (`0x12A180`), then the AI on and the stream request around the player (`0x3A91A8`); phase 2, for races, waits until the stream is at least gp−0x5174 done, 120 ticks have passed, channel 0 isn't playing, and the view and NIS are idle; phase 3: state 1 with parameter 3. (Re-read 2026-10-14 and ported, `ssx3_hud::flow`: the time and points challenges are kinds 5 and 6 (`[0x535610]`), the other modes `[0x535611]` not 0; the gondola's flight is queued only for a race (kind 0, `+0x18` = 1), and phase 2 waits only then; the stream's view is the camera's other slot (`+0xB0` = 0), radius 45,000 (gp−0x5178), in to 20,000 (gp−0x5174); channel 0 not loading is `0x278F00` ≠ 1, the start transition `0x278FC0`, and view 0's screen transition idle: `0x230688` is the GameModule's transition manager by index (`+0x5C` + 4i), not a camera; its script interface's `+0x44` (`0x2E49B8`: a capture asked, `+0x60`, and pending, `+0x64`) and its `+0x44` (running) both clear; ported 2026-10-20 as `Status::transition`, the port's two transitions on the view, the reset's and the cinematics'.) Phase 0 read again 2026-10-14: once `riders_ai_hide_settled` (`0x12ABD0`) says so, `0x12B030` (`riders_ai_delete`, then `0x10F3B8`, `+0x10` 0) and, with `[0x535604]` above 1, `0x12B000` (the actors' delete `0x12AED0`, then `0x10F3B8`), then `riders_create_ai` (`0x128958`): every AI rider is made anew, its controller (`ai_reset`, `ai_init`) included, where the pause menu's restart keeps them (ported: `ssx3_race::race::Race::renew_ai`, `ssx3-game`'s `ride::ai_anew`). What the player sees through it after Next Heat (the standings closed by state 7's leave once `replay_race_end` has restored the loop's return frame, the gondola's flight, the song box from `music_game_event(20, 1)`, "Loading…"): [ui.md](ui.md), *Next Heat and the screen during the retry* (2026-10-20).

**State 10, the start** (`gamestate_start_enter` `0x235498`, `gamestate_start_tick` `0x2356D0`, `gamestate_start_leave` `0x235740`). Enter: `+0x1C` = whether the transport's flight plays (`nis_in_flight`, `0x27A7A8`); the Reward interface's `0x158EA0`; **the next state: World Circuit outside the back country, 4 (straight to riding); else 1 with parameter 1 in World Circuit, 0 otherwise**; free ride's riders in PreRace; the back end's mode 0; **the scripts reset and started** (`wscriptman_reset`, `scripts_start`); a station event registers the player (`0x146E10`); the AI on outside free ride; the loading text's bit 0 cleared; World Circuit with `+0x14` starts channel 1 (`nis_play(1, 1, 0)`), outside World Circuit with none playing channel 1 is started and, if it doesn't play, channel 0, without the start transition's fade in (`nis_play(…, 0, 1)`: the race's intro, [nis.md](nis.md)); the music resumed, `0x2A4890`. Tick: when `+0x1C` and `nis_in_flight` (`0x27A7A8`, *The skies' hand-over*) no longer holds, the section manager's `+0x1A4` = 1 and `+0x1C` = 0; once the NIS's channel 1 is idle, the next state. Leave: the challenges put away and started, the replay reset and restarted, World Circuit sets the event's slot (`0x145DD0`), the Time and Points Challenges `0x2383E8`, the view flag cleared.

Its **side sequence** (`gamestate_start_side_begin` `0x234E18`, `gamestate_start_side_tick` `0x234F58`, `+0x10` the phase, `+0x18` ticks): begin: the replay reset, the NIS's lists (`0x278A00`, `0x2788C0`), the riders' placement started (`0x12AB20`, `0x12AC48`); in World Circuit, for a back-country event when `0x145D38` (NewPlayer, the player's controller's `+0x3C`, the event) agrees, three of the sound object's flags and `+0x14` = 1; Quick Play `0x27A820(0)`. Phases: 0 waits for the NIS (`0x278A80`); a back-country event plays its intro (event 14: sequence 0x1D on channel 1, the music paused, sequences 0 and 1; 15 and 16: 0x1E and 0x1F, then 0x10 and 0x11; without that intro (`+0x14` clear), only a back-country event with the section manager's `+0x1C8` (the transport's relocation) queues 0x10 and 0x11, flags 3, on channel 1 behind the flight: corrected 2026-10-11 from the disassembly, `0x235104` branches past them when `event − 14 ≥ 3`, so a transport to a course or a station has no arrival). `+0x14` is state 10's own field (the side sequence runs on state 10's object), which state 10's enter reads to start channel 1 in World Circuit (`nis_play(1, 1, 0)`). 1 waits for both channels (ported 2026-10-11 with the back country's intro, `ssx3_hud::flow`'s `side_begin`/`side_tick`, the load running it to its end; [nis.md](nis.md), *The back country's first visit*). 2 waits for the placement (`0x12ABD0`, `0x12ACF8`), selects the game mode (types outside 6–11), writes the AI count and characters, places the riders (`0x12B030`, `0x12B000`, `0x128958`; with no AI, `0x128998`; Quick Play or not a race with none goes to 3 at once). 3 waits for `0x12A180`; races set the AI on; the Time Challenge in World Circuit `0x128A10`. (Phase 2 re-read 2026-10-14 from the disassembly: `gamemode_select(manager, NewRace's type)` for types outside 6–11, which resets the old handler and sets the new one up as a new event (`gmhandler_reset`, `gamemode_init_handler`); the AI count `+0x10` − `+0x14` into NewRace (`newrace_set_ai` `0x144D98`) and each AI slot's character and override from the manager's `+0x18`/`+0x40` lists from the riders' manager's `+0x7C`; the AI riders and actors deleted, `0x128958` (`+0x94` 0, then `riders_create_ai`); with a count of 0 and a World Circuit race, `0x128998(…, 0)`. Phase 3 waits on `riders_ready` (`0x12A180`, else `riders_setup_step` `0x1296F8`), then for a race `riders_restart(0)` (the AI riders) and the AI and actors on (`+0x14`, `+0x8C`). Free ride's handler (`0x23B048`) has `+0x10` and `+0x14` 0: no AI. Ported: `ssx3-game`'s `ride::side_place`, `ssx3_race::race::Race::create_ai`.) 4: with `+0x14`, waits 180 ticks. 5: done (`+0x44`). Its end (`0x235448`) stops the NIS and sets phase 5.

**State 11, free ride while an event streams in** (`gamestate_freeride_enter` `0x236778`: the back end's mode 0, the replay reset, World Circuit's rider slot flags cleared; `gamestate_freeride_tick` `0x236838`): with the section manager's `+0x1C8` set, phase 0 waits until the event's sections are in (`0x22D268`), then asks the stream manager for the player's surroundings (`0x3A91A8`, the view's slot) and sets the view flag; phase 1 waits until that stream is at least gp−0x516C done and the view, its controller and the NIS are idle, then `0x27A718`, clears `+0x1C8` and reloads the event's sections (`section_load_event(…, 7)`), phase 2. Pause menu 4 belongs to this state ([ui.md](ui.md)). The riders keep their phase through it: from free ride (native 68's change) they ride on in the Race phase; after the transport's state 14 (PreRace) they wait (ported: `Flow::race_runs`). Read again 2026-10-11: phase 0's centre is `rider_spawn_point` of the player's rider (`0x123F38`, [rider.md](rider.md): with a pending placement, `Rider+0x6E4` ≥ 1, by its actor byte `+5`: 1 the start record (kind 1, `Rider+0x86C`), 2 the kind-2 record 0, 3 by the event loaded (a course or the debug track: kind-2 record 1; the back country: kind-2 record `+0x86C`; a station: record 0), 4 kind-2 `+0x86C` raised by gp−0x78A8; the point dropped to the ground by a pick from 200 cm up; else the rider's place `+0x110`), the view slot the one the player's camera doesn't use (`+0xB0` of view 0's camera zero → slot 1), its `+0x250` (on) set and the radius gp−0x5170 = **45,000**; phase 1 reads `zones_view_radius_all` of that slot against gp−0x516C = **20,000**, view 0's screen transition (`0x230688`, the GameModule's transition manager 0: its capture pending, the script interface's `+0x44` `0x2E49B8`, and running, `+0x44`; ported 2026-10-20, `Status::transition`) and `nis_waiting`. The kind is the bound actor's: `rider_spawn_point` (re-read 2026-10-20 in the disassembly at `0x123F54`) takes `Rider+0x6D8` (the script object acting the rider) through `actor_ext` (`0x27C680`) and its byte `+0x05` while `Rider+0x6E4` (the rider's script side `+0x6D0`, its `+0x14`) is above 0, read as the rider being acted; in state 11 the player is acting in the looping flight, whose actor's byte is 3 in every flight ([nis.md](nis.md)), so the kind-3 record. Who turns the arrival's view off again isn't followed (the port leaves it on). Ported: `Flow::freeride_tick`, `Event::StreamArrival`, `Event::LoadEvent`.

**State 16, a replay** (`gamestate_replay_enter` `0x236EC0`): scripts reset and started, the loading text's bit 0 cleared, the replay menu (17). Leave (`0x236F10`): the challenge's end and the challenges put away.

### The riders' phases (`riders_set_phase`, `0x113B10`)

The riders' manager's `+0x00` is its phase (`+0x04` the previous; `+0x98` the phase's object, from `+0xAC`…`+0xC8`; `+0xA0` its name): 1 `GameInit`, 2 `Freeride`, 3 `PreRace`, 4 `Countdown`, 5 `Race`, 6 `EndRace`, 7 `Shutdown` (`riders_phase_select`, `0x113B48`). The states set 3 (states 1, 10, 14), 4 (3), 5 (4) and 6 (the Race phase's own tick).

## The game-state word

`0x4A23D0` (gp−0x6A0), its kinds' table `0x4424F0` and the history `0x5360E8` are in [ui.md](ui.md). `gamestate_flags_set` (`0x244118`) sets the word from a kind without pushing (the GameModule's constructor sets kind 0). The bits, from their readers: **0x01** the riders and most of the world paused ([main.md](main.md)); **0x02** object group 1 frozen; **0x04** group 3 frozen; **0x08** not followed; **0x10** group 2 frozen; **0x20** the GameModule's states don't step. So kind 1 (the pre-race screen, `0xFFFFFFDB`) freezes everything but group 3 (the effects and transitions) and the states; kinds 2, 3, 5, 12 (`0xFFFFFFDF`, the pause menu and other overlays) freeze everything but the states.

## Into an event in place

`section_enter_event` (`0x22D6B8`, read again 2026-10-11): it acts only in World Circuit (`0x535611` = 0) with the kind byte free ride (4), **the section manager's event loaded** (`+0x1BC`, not NewRace's) outside the back country (14–16) and the ride state's entry not 1; then the back end's mode 0 and, with the GameModule in state 4, the player's trick statistics and bests (`0x12B180`) and the riders' manager's `+0x0C` cleared, NewRace's kind and type by the entry (the inner test for a back-country event, which would keep free ride, can't be reached), committed, `gamemode_select` for the type (the handler's set-up: World Circuit's heats or a trick event's seats, from the race's generator) and state 1 with parameter 1, not at once. NewRace's event isn't changed: the free ride is already on the event's course. State 1's enter writes the AI count and their characters, and its leave makes the missing AI riders (`riders_create_ai` through `0x128958`) and places every rider (`riders_restart_in(3)`). Ported (`Flow::enter_event`, `Event::EnterEvent` handled before the state step in `ssx3-game`'s `ui/hud.rs`, `ride::enter_in_place`): the handler made as the race's load makes it (`ride::trick_event`, `ride::race_event`) from the race's generator as no event holds it (`Ride::race_rng`: the load's seed, given back as an event is put away), the race made again with the event's riders (`ride::make_race`) keeping its rules, rivalries (not decayed: World Circuit), random numbers and painter, the AI riders' models and boards drawn (`ride::reseat`), the cinematics' cast set (`Cine::set_cast`) for state 1's intro, the overlays' names and the music's event. What differs is in [deviations](../deviations.md) (*The front end*). **The scripts' world goes on** (read again 2026-10-16: neither `section_enter_event` nor state 1 calls `race_reset` or `wscriptman_reset`): what the free ride's scripts did stays; but the mode bytes `0x535610`–`0x535612` the scripts' mode tests (natives 42, 43, 108, 110) and `wscript_mission_query` read are live, so every instance activated from then on (the course's finish among them) runs its event-1 script as the race's, and state 1's leave destroys the free ride's missions and puts every challenge's objects away (the Big Challenges' green markers, `mdl_*_bigchal_*`). Ported 2026-10-16: `Scripts::set_modes` keeps the scripts' mode bytes on NewRace's (`sync_script_modes` in `ui/hud.rs`, World Circuit), and state 1's leave runs `clear_missions` and `start_missions`; before, the port kept free ride's bytes, so the finish's free-ride barrier ("Off limits") stood across the race's finish and the challenges' markers stayed up (`retail_missions.rs`, `an_event_entered_from_free_ride_puts_the_challenges_away`). To see it: `ssx3-game --ride 8 --circuit --event ARA1 --event-type 12 --auto` starts Snow Jam's free ride, whose autopilot rides into the start volume (about 5 s in) and races to the finish and its results (`--frames 16000`).

## The game modes (`GameModeMan`)

The event's runner (`gamemode_man_get`, `0x237BD0`: tag `GameModeMan`, 0xA0 bytes at gp−0x4A4; gp−0x4A0 the current one, which [race.md](race.md) calls the event's state; also `[gp−0x848]+0xC0`). It makes ten handlers on first use (tag `GM Handler`; `0x536068`, one per slot; slot 3 unused).

| Field | |
|---|---|
| `+0x00` | the heat (1–3) |
| `+0x04` | the handler (0–9) |
| `+0x08` | the event type (0–13; [backend.md](backend.md)) |
| `+0x0C` | the mode (0 World Circuit, 1 Quick Play, 2 Multiplayer) |
| `+0x10`, `+0x14` | the riders in all and the humans (the AI count is the difference) |
| `+0x18`–`+0x3C` | each slot's character (−1 none) |
| `+0x40`–`+0x64` | a second list of 10 (cleared with the first) |
| `+0x58`… | the heats' times ([race.md](race.md)) |
| `+0x68`, `+0x6C` | a challenge's locations (points challenges: 14 and 5, 15 and 6, 16 and 4) |
| `+0x70`, `+0x74` | the next state, the last |
| `+0x78`, `+0x7C` | a challenge's time limit (ticks) and target (× 100) |
| `+0x84` | set when a handler is chosen |
| `+0x98`, `+0x9C` | heats continuing; the event done |

**Choosing the handler** (`gamemode_select(manager, type)`, `0x238038`; from the load, `section_enter_event`, the start's side sequence, transport, the restart dialogs): the old handler's `+0x1C` (`gmhandler_reset`), the type and mode stored, then by type:

| Type | Handler (not Multiplayer) | Multiplayer |
|---|---|---|
| 0 Race | 1 | 8 |
| 1–3 Slope Style, Half Pipe, Big Air | 0 | 9 |
| 4 Rival Time Challenge | 5 | 5 |
| 5 Rival Points Challenge | 6 | 6 |
| 6–8 Time Challenges | 4 | 8 |
| 9–11 Points Challenges | 7 | 8 |
| 12 Free Ride | 2 | 8 |
| 13 Mission | unchanged | 8 |

Then `gamemode_init_handler` (`0x2381B0`): the handler's set-up (`+0x14`) and six words at `0x5360D0` cleared.

**A handler's vtable** (base `0x47C648`): `+0x0C` destroy, `+0x14` set-up (default `gmhandler_pick_characters` `0x23C4F0`: heat 1, the rider count from the setup, the player's character in its slot and the other nine shuffled into the rest), `+0x1C` reset (`gmhandler_reset`, `0x238B58`), `+0x24` and `+0x2C` clear the results (`0x238C08`, `0x238C80`: the places to 9, the times to 0 or 9, the DNF flags), `+0x34`, `+0x3C`, `+0x44` **a rider's results**, `+0x4C`, `+0x54`, `+0x5C`.

**Handler 1's set-up and the seating** (`0x239FE0`, read 2026-10-10; the GameModeMan at gp−0x4A0: `+0x00` the heat, `+0x18`… six base characters, `+0x40`… six override characters (0 none), `+0x70` the next heat, `+0x84` the event won; the handler's `+0x08`, `+0x0C` the heats seated, `+0x10` + (heat − 1) × 0x18 six characters a heat). The heat is taken from `+0x70`; outside World Circuit (`0x535611` not 0) a heat other than 3 becomes 3 and clears `+0x0C`. Heat 3 with `+0x0C` clear seats: outside World Circuit `gmhandler_seat_shuffle` (`0x23A3C8`), then `gmhandler_seat_heat` with the heat taken as 1, the results' rows cleared and the handler's `+0x2C`; in World Circuit the player, the location's rival and the three placed in heat 2 (`0x536108`), then `gmhandler_seat_heat`. Heat 3 then clears the places and times, sets `+0x70` = 3 and `+0x0C` = 1. **So in Quick Play only the first set-up seats**: the restart in place and the retry run `gamemode_init_handler` again with `+0x70` still 3 (`race_results` leaves it 3, and its "otherwise" sets `+0x0C` = 1 too), so every rider keeps its character; only `gmhandler_reset` (`0x238B58`: the heat and `+0x70` 0, `+0x84` = 1) brings a new seating.

`gmhandler_seat_shuffle` (`0x23A3C8`): the player's character (`newplayer_character` of the first used slot) and the location's rival (`location_rival`); two draws of the race's generator (`0x4C8F48`, `race_rng_next`): a = r₁ % 7 + 10, b = r₂ % 6 + 10, plus 1 when b ≥ a (so 10–16, distinct); then the characters 0–9 but the player's and the rival's (at most eight) after them: ten entries, shuffled (`race_rng_shuffle(list, 10)`). Written: `+0x10` the player, `+0x14`–`+0x24` entries 0–4 (heat 1's five others), `+0x34`–`+0x3C` entries 5–7 (heat 2's last three), `+0x50`, `+0x54` entries 8–9 (the final's last two). `gmhandler_seat_heat` (`0x23A540`): for the heat's six (`+0x10` + (heat − 1) × 0x18, heat at least 1), a character below 10 goes to the base (`+0x18` + 4k) with no override, one of 10 or more to the override (`+0x40` + 4k) with the player's character as the base; the player's slot's override is `0x147410` of the player. State 1's enter then writes each AI slot's character from these.

**World Circuit's heats** (`gmhandler_heats_setup` re-read in full 2026-10-11; ported, `ssx3_race::event::RaceEvent`). The set-up first clears `+0x9C` and takes the heat from `+0x70`; `+0x7C` and `+0x8C` cleared. **Heat 2**: `+0x14` 0, `+0x10` 5, `+0x98` 0; unless the handler's `+0x08` is set, the semi-final's seats are the player's character and then the qualifier's first three by the order (`0x536108`, the player's slot passed over; each slot's override when it has one, else its character), after which its last three are the shuffle's; `gmhandler_seat_heat`; `+0x6C` −1, `+0x74` = `+0x70` = 2, the results (`0x536040`) and the semi-final's row set to 0x09090909 (`memset` with 9), the places (`0x536130`) to 0, `+0x78`, `+0x80`, `+0x84`, `+0x88`, `+0x90`, `+0x94` 0; the handler's `+0x08` = 1, `+0x0C` = 0. **Heat 0 or 1** (a new event, `gmhandler_reset`'s 0): `+0x98` 0, `+0x10` 5, the heat 1, `+0x14` 0; with `+0x84` the seating (`gmhandler_seat_shuffle`, `gmhandler_seat_heat`); the three rows to 0x09090909 and the handler's `+0x2C`; `+0x6C` −1, `+0x90` 1, `+0x94` 0, `+0x70` = `+0x74` = 1, `+0x78`, `+0x80`, `+0x84`, `+0x88` 0; the handler's `+0x0C` and `+0x08` 0. **Heat 3**: `+0x10` 5, `+0x98` 1, `+0x14` 0; unless the handler's `+0x0C`: in World Circuit the player, the location's rival and the semi-final's first three (as above), then `gmhandler_seat_heat`; outside it the shuffle and heat 1's seats (the heat taken as 1 for `gmhandler_seat_heat`), the rows and results cleared; then `+0x6C` −1, `+0x74` = `+0x70` = 3, the results, places and the final's row to 0x09090909, the same words 0, the handler's `+0x0C` = 1 and `+0x08` = 0. So the rival rides only the final; the shuffle's two characters of 10–16 are dealt among the seats like the rest. What `race_results` leaves decides the next set-up ([race.md](race.md), *Results*): a failed heat sets the handler's `+0x08` and `+0x0C`, so its retry keeps the seats; World Circuit's final in the first three sets `+0x70` = 0, a new event next time.

| Handler | Vtable | Size | For | Set-up, results |
|---|---|---|---|---|
| 0 | `0x47C9F0` | 0x7C | trick events in heats ([events.md](events.md)) | `gmhandler_trick_setup` `0x238CF8`, `score_results` |
| 1 | `0x47C988` | 0xD0 | races in heats | `0x239FE0`, `race_results` |
| 2 | `0x47C850` | 4 | free ride | `0x23B048`, none |
| 4 | `0x47C7E8` | 0xC | Time Challenges | `0x23B140`, `0x23B340` |
| 5 | `0x47C780` | 4 | the Rival Time Challenge | `0x23B598`, `race_results_win` |
| 6 | `0x47C718` | 4 | the Rival Points Challenge | `0x23BA70`, `0x23BC90` |
| 7 | `0x47C6B0` | 0xC | Points Challenges | `gmhandler_points_init` `0x23BFA8`, `0x23C1B0` |
| 8 | `0x47C920` | 0x2C | Multiplayer races (and the rest) | `0x23AB60`, `0x23ACD8` |
| 9 | `0x47C8B8` | 8 | Multiplayer trick events | `0x239C60`, `0x239DA0` |

**The race's random generator** (`0x4C8F48`, the game's kind of generator: `rand_seed` `0x317680`, draws `0x317730`): seeded once per load (`race_rng_seed`, `0x237B88`): offline with a draw of `rand_clock` (`gamemodule_load` at `0x22EFD8`), online with a draw of `rand` from the host's restored state (`gamecomm_sync_at_load`); PCSX2 2026-10-21: a fresh boot's Quick Play race's generator was `rand_seed(0x2EC5A792)` then 52 draws, no draw of `rand`; drawn by `race_rng_next` (`0x237BB0`) for the AI's trick scores (`newrace_ai_score`) and four more callers. A port that wants the same AI scores must seed it the same way.

## Sections: the world streamed by event (`SectionMan`)

The world is split into **50 sections** (the kind-16 blocks' locations, [scripts.md](scripts.md)). Each event names the ones it needs (`0x44208C`, 0x28 bytes an event: the count, an extra section and a second (−1 none), then up to seven): its own section (events 0–21 are sections 0–21), the ones on the way (22–42), its area's base section (44–48) and 43. The debug track (22) is section 49 alone.

| Event | Sections |
|---|---|
| 0–4 (races) | own + two or three of 23–41, base 44–48, 43 |
| 5–16 | own + one of 22–42, base, 43 |
| 17–21 (stations) | own + four or five, base, 43 |

`section_load_event` (`0x22D078`) unloads every section but the event's, 43 and 44–48 (which stay), and loads the event's, its sky (word 2) and word 3 (43 in all 22 events), each through `section_request_activate`, so all of them become active (zone state 6, [loading.md](loading.md)) as their loads finish; `section_stream_event` (`0x22CE98`) queues them without the blocking load. The section records (`0x441D68`, 16 bytes: the index, an id (−1; 0 for 49), the state, a priority class: 0 the events' and connecting sections, 1 section 43, 2 the bases; priorities 0.9, 0.91, 0.92 from `0x44BE08`).

**The tick** (`section_tick`, `0x22D8C8`, also run by the load): each queued section moves through its states (0 idle, 3 queued, 4 queued and blocking, 6 loading, 8 loading and blocking, 5 unloading, 7 unloaded, 1 and 2 loaded; a loaded section whose area type is 4, `0x144D50`, goes to `0x22DE48`). For queued sections a path `data/worlds/` (or `data/worlds/_` when `0x3A9350` ≥ 2) + a name from the back end (`0x144D38`) is built and each is requested with its priority (`0x3A9418`). The stream mode `+0x1C4` (4 while a blocking load runs, 2 loading, 3 with no event, else 0 or 1) picks the stream budget (`0x441D50`: 256,000, 460,800, 819,200, 819,200, 819,200) for the world's stream manager (`0x3A6BA8`). `+0x1B4` drives an event change: 1 or 3 call `section_event_ready` (state 11 and the side sequence), 4 waits for the side sequence to finish, then `0x22DFE0` (state 10). `+0x1D0` is 1 when nothing blocks. Read in full 2026-10-09: the first pass over the queue removes the sections idle, loaded (1) or active (2) (a sky among them handed to `0x22DE48` first), notes those to start (3, 4; 4 also blocking), tries each unload (5 → 7 when `zones_location_unload` takes it; unloading either way), and moves 6 → 1 and 8 → 2 (`zones_location_activate`) once the location is loaded (else loading; 8 also blocking) and 7 → 0 once unloaded (else unloading); then, when nothing is unloading and something waits to start, each 3 and 4 is asked of the zone manager with its class's priority (→ 6 or 8 when taken). The mode is 2 while anything loads, 3 with `+0x1C0` clear, 1 with both views on, else 0; a blocking section (or the event change's phases 3–4) makes it 4 and `+0x1D0` 0. With an empty queue and no event change the tick does nothing (the rate and `+0x1D0` stay). **Ported** with the request calls and `section_load_event` in [ssx3_fx::stream](../../crates/ssx3-fx/src/stream.rs) (`Sections`; the queue kept in the order requests come; the event change below).

**The skies' hand-over** (read 2026-10-11 in `section_tick`'s decompile and `0x22DE48`/`0x22DE88`'s disassembly; ported, `Sections::sky_loaded`, `sky_swap`, `skybox`, and `ssx3-game`'s `render/sky.rs`, which spawns every sky location at the load and shows the `SkyBox`'s). `section_tick` first runs `section_sky_swap` while a swap is pending (`+0x1A8`), even with nothing queued. In its pass over the queue a section found loaded (1) or active (2) whose back-end area type is 4 (`0x144D50`: the skies, 44–48) goes to `section_sky_loaded` (`+0x1AC` the sky, `section_request_activate`, `+0x1A8` set; nothing if it already is the one), and any active section, the swap pending, runs `section_sky_swap` at once. The swap acts only with `+0x1A4` set: every other sky section let go, the `SkyBox` (the GameModule's `+0x14`) cleared and given the sky record's location when it shows another (`skybox_clear` `0x353860`, `skybox_set_location` `0x3537B8`), and `+0x1A4`, `+0x1AC` (−1), `+0x1A8` cleared. `+0x1A4` is set by `gamestate_start_tick` once **`nis_in_flight`** (`0x27A7A8`: the NIS's playing channel `+0x550` is 1 and its first entry's situation is the flight's, 0xC–0xE or 0x12–0x14) says no for a state 10 that entered while it said yes (state 10's `+0x1C`), by native 68's mode 5, and by the race's load (`gamemodule_load_world` `0x22F6A0`, at `0x22F960`: right after `section_load_event`, before its ticks, so the event's sky section, loaded in them, gives the `SkyBox` its first location; ported 2026-10-20, `Streaming::load_sections`); `section_stream_event` clears it before asking for the sky. So after a transport the sky changes as the flight ends, the arrival's start.

**The event change** (read 2026-10-11). `section_stream_event` (`0x22CE98`, the transport's and native 68's) lets go every section but the event's, 43 and 44–48, sets `+0x1BC` the event and `+0x1C0` = 0 (no blocking load: the stream mode 3, 819,200 B/s), asks for the event's sections (`section_request_load`: loaded, not activated), its sky (word 2, `+0x1A4` cleared first) and word 3, then `section_change_start` (`0x22D630`) with its kind; `section_load_event`'s last call is `section_change_load` (`0x22D658`). Both take a kind, 7 meaning the event's from `0x442420` (8 bytes an event: its id, the kind): the races 2, slope style 3, big air 4, half pipe 5, the back country 6, the stations and the debug track 1; the race's load passes 0 (`0x22F944`: no change). `section_change_start`, with a kind and no change: `+0x1B8` the kind, `+0x1B4` = 1. `section_change_load`, with a kind: 0 → 3 (the kind kept), 1 → 3, 2 → 4. `section_tick` then runs even with its queue empty: phase 1 calls `section_event_ready` and goes to 2; phase 3 calls it and goes to 4, and blocks; phase 4, once nothing blocks and the side state is done (`0x22DFC0`), calls `section_change_restart` (`0x22DFE0`: `0x22E170` with NewRace's event record's id, the riders' manager's `+0x2C`(3) only with `+0x1CC`, which only `0x22E108` sets and nothing calls, then state 10 not at once) and clears `+0x1B4` and `+0x1B8`, else it blocks (`+0x1D0` = 0, the stream mode 4). So the transport goes 1 → 2 (state 11) → 4 (state 11's `section_load_event`) → 0; native 68's load from free ride goes 0 → 3 → 4 → 0. `section_event_in` (`0x22D268`): every one of the event's sections, and its sky and word 3 when their records have a location, in state 1 or 2 (`section_in`, `0x22E068`). Ported: `ssx3_fx::stream::Sections` (`stream_event`, `load_event` with the kind, `tick`'s `Change`, `event_in`, `CHANGE_KINDS`), the GameModule's side in `ssx3_hud::flow`.

Fields: `+0x1A4` a flag the start sets, `+0x1A8` a pending request (`0x22DE88`), `+0x1B0` the GameModule, `+0x1B4` the change's phase, `+0x1B8` its kind, `+0x1BC` **the event loaded**, `+0x1C0` its load blocks, `+0x1C4` the stream mode, `+0x1C8` a relocation pending (transport), `+0x1D0` not blocking.

## The modes around a race

**The mode base** (`mode_base_new` `0x231CC0`, vtable `0x47D3D0`): `+0x04` a timer starting at 0.2 s, `+0x08` leaving. Its tick (`mode_base_tick`, `0x231D08`) moves the timer up by 1/60 while leaving, else down to 0; may-leave (`mode_base_may_leave`, `0x231CE0`) sets leaving and says yes once the timer is back at 0.2: so a mode that has run 0.2 s takes 0.2 s (12 ticks) to leave. A loading screen may leave only when the load is at 100 % (the game manager's `+0x38`; `loadscreen_may_leave`, `0x231C60`).

**The game manager's `+0x38` is the load's progress**, not a fade ([main.md](main.md)): its first float is the percentage the loading screens print (`%3d%%`) and wait on (100), moved toward the targets set by `0x317278` (43.5, 55, 93, 99 through the race's load; main.md's 10.0 at a switch) at a rate set by `0x317258`.

The chain: **PreStartScreen** (vtable `0x47D388`) → **InitLoadScreen** (`0x47D340`) → **StartScreen** (`0x47D220`: `data/ui/su`, the memory card check `cFEStateMemCard`) → FELoad → the front end. To a race: **PreGameLoadScreen** (`0x47D2F8`) → **cGameLoadScreen** (`0x47D1E0`, `gameloadscreen_load` `0x232CF8`: `data/ui/gl` and one of `cGameLoadStateOutLodge`, `cGameLoadStateConquer` (World Circuit: the controller layout, `110ctrl_load`), `cGameLoadState` (Quick Play / Multiplayer and the challenges: `102MPMatch` or the single-player screen, the course or both characters' pictures, the rankings, the location and title texts)) → the GameModule. Back: **PreFELoad** (`0x47D2B0`) → **FELoad** (`0x47D198`, `feload_load` `0x233310`: `data/ui/fl` and `cFELoadStateInLodge`, `cFELoadHintState` (a random hint) or the multiplayer stats). The plain modes spin and fade the load indicator (the game manager's `+0xA4`: `+0x00` its spin, `+0x04` its alpha) and ask for the next mode as soon as none is pending.

### The loading screens

Read 2026-10-10 and ported (`ssx3_hud::loading`, `ssx3-game`'s `ui/loadscreen.rs`).

**The switch's timing** (`main_loop`, [main.md](main.md)). One pass a frame: the switch, then the ticks (at most 12, the rest dropped), then the draw. With a next mode set in phase 0 the progress is `ease_init(10)` (value 0) and the next mode's load starts; phase 1 eases the progress each pass (`ease_update`) until the load is done, then puts it at 100 (`ease_reset`); phase 2 asks the current mode's may-leave each pass, and on yes swaps. So a loading screen is the current mode while the next module loads, and stays after it until it may leave.

**The progress** (the manager's `+0x38`, `ease_*`). `ease_set_target(t)` at tick n0 keeps the distance d = value − t and k = −1.5 ÷ (rate × (t − the target before) × 0.01) (gp−0x2EFC); each update the value is t + d × e^((n − n0) × 1/60 × k). With the rate 10 the value closes on a target with a time constant of (step ÷ 15) s. The GameModule's load sets 43.5, 55, 93 and 99 as it goes, the FEModule's four of its own; done, 100.

**The mode base's fade** (`mode_fade_draw`, `0x231D50`): with the timer above 0, a black quad over the screen at alpha min(timer × 5, 1) (the draw state's layer field, `+0x08` bits 5–9, set to 31: drawn over the mode's own), queued before the mode's own draw, which is skipped at 1. A mode entered is black until its first tick; one leaving (`mode_base_may_leave`) climbs back over 12 ticks. The FEModule's draw, the GameModule's (`0x22B0DC`), StartScreen's, cGameLoadScreen's and FELoad's use it; the plain modes' don't. Ported 2026-10-14 (`ssx3-game`'s `mode::ModeFade`).

**PreGameLoadScreen and PreFELoad** (vtables `0x47D2F8`, `0x47D2B0`; `+0x04` leaving, 0 at construction, `0x232658`, `0x232670`). Tick (`pregameload_tick` `0x232868`, `0x232940`): the indicator's spin (`0x231F70`), its alpha up 1/12 a tick to 1 (gp−0x5188), or down 1/12 to 0 once leaving (gp−0x518C); with no next mode pending, cGameLoadScreen (or FELoad) asked for. May-leave (`0x2326E8`, `0x232720`): leaving = 1, yes once the alpha is exactly 0. Draw (`pregameload_draw` `0x232758`, `0x2327E0`): when the graphics manager allows a frame, the indicator only (`load_indicator_draw` `0x231FB0`): the 2D projection over 640 × 480, the texture `+0xA0` (uploaded by `ssx_game_init` from a shape file inside the executable, `0x47A748`, 0x7E0 bytes, its image `load`), a sprite (`renderer_sprite`) centred at (599, 445) (gp−0x51A0, gp−0x519C), reaching (sin(spin × 2π) + 1) × 9 to each side and 18 up and down: a coin turning once a second, white at the alpha.

**cGameLoadScreen** (vtable `0x47D1E0`): load `gameloadscreen_load`; enter (`gameloadscreen_enter` `0x233138`): `0x369AC0`, **the GameModule the next mode** (`game_new_gamemodule`), gp+0x124C = 0, the overlay music's sound; tick (`gameloadscreen_tick` `0x2332E0`): the UI engine's tick, then the mode base's; may-leave (`0x2331A0`): `loadscreen_may_leave` (at 100 %, then the base's); draw (`gameloadscreen_draw` `0x233268`): the fade, the UI engine unless at full black. **FELoad** (vtable `0x47D198`) is the same with the FEModule next (`feload_enter` `0x2337A0`, `game_new_femodule`; tick `0x233948`, draw `0x2338D0`, may-leave `0x231C60`).

**cGameLoadState** (vtable `0x47C468`, 0x4C bytes, `+0x48` the load screen): setup (`gameload_state_setup` `0x245128`): `102MPMatch` in Multiplayer, else **`99QPEvent`**, with thread 0, then `gameload_mp_player` (`0x2466C0`) for players 0 and 1, which acts only in Multiplayer (the player's stats bars and level, `0x47B7B8`/`0x47B7C8`, the character picture). Its transition in (`gameload_state_transition_in` `0x245208`, never done, so run each tick): the object `%` gets `%3d%%` of the progress (truncated); with its second argument, the two players again. Each object made (`gameload_state_object_made` `0x2452A8`) goes to `gameload_qp_object` (`0x245EB0`) outside Multiplayer, by name:
- `Location`: `%s-%S`, the peak's name (`kT_Peak1name`–`3`) and the event's;
- `Title Quick Race`, `…SS`, `…BA`, `…SP`, `…Race` (free ride), `…BC` (both challenges) by the kind (`0x535610`), and `et_race`, `et_SS`, `et_BA`, `et_SP`, `et_TChal`, `et_PChal` (none for free ride): the kind's shown (drawn bit on);
- `ec_beg`, `ec_inter`, `ec_expert`: the event's level of play (`0x144D18`, the record's `+0x60`: 0, 0, 1, 2, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2 for events 0–16) shown;
- `vert drop percent` and `cou leng percent`: `kT_OVRCMNNumberOfFeet` of the event's vertical drop and course length in feet (two tables of 17 words copied to the stack from `0x47B648` and `0x47B600`);
- `rider name`: the first player's character's full name (`0x14EE58`: `charDB`'s `+0x00`; characters 10–29 from `0x43F638`);
- `player rank num`: `kT_OVRCMNLevelNum` of the character's level (`stats_average_level`), or 1 with bit 1 of the player's word at `0x5302B8` + slot × 0xC;
- `map box`: the course picture as its texture (`+0x78`, `+0x7C` cleared): `gameloadscreen_load_pics` (`0x232F20`) read `data/ui/courspic.big|<code>.ssh` (`0x442550`, the event's code; past 16 the first) at once and uploaded it into the load screen's `+0x10`.

**cFELoadHintState** (vtable `0x47C1F8`): setup (`feload_hint_setup` `0x245660`): `101QPMPHints` with thread 0; the hint number n = gp−0x4D8 + 1, and when n is 12 the counter steps on first (so hint 12 is never shown), then the counter becomes (counter + 1) mod 15: hints 1–15 in turn but 12, from 1 at boot (the word is 0 in the image); `hint title` and `hint body` take `kT_FEHINTTitle<n>` and `kT_FEHINTDES<n>`; `Bitmap0000` the rider's picture (`feload_load_pics` `0x233518(…, 1)`: `data/ui/charpic.big|<name>_flat.ssh`, the names at `0x442528`, the first used slot's character, or with `0x534530` set the character of slot (`0x534538` = 0)). Its transition in (`feload_hint_transition_in` `0x2457F0`) prints the progress as cGameLoadState's. Which FELoad state (`feload_load`): the hint unless the GameModeMan's `+0x9C` (the event done) is set outside World Circuit; then `100QPStat` (`0x245890`; Multiplayer `103MPStat` with `0x246C88` per player), its objects filled by `feload_qpstat_object` (`0x247478`) from the last run's statistics (interface 8, `0x1552E0`; below): the name, the level (`kT_OVRCMNLevelNum`), five counts (`+0x2C`, `+0x28`, `+0x18`, `+0x20`, `+0x0C`), the time tricks were held (`+0x48`, minutes and seconds), and `+0x88` (the objects' names at `0x47B9E8`–`0x47BAA8`).

**`100QPStat` in full** (read 2026-10-11; ported, `ssx3_hud::loading::LoadScreen::qp_stat`, `ssx3-game`'s `ui/loadscreen.rs`). `feload_load` (`0x233310`) chooses: the resume value 39 (the lodge) the in-lodge state; else with the `GameModeMan`'s `+0x9C` clear or the set-up's mode (`0x535611`) World Circuit (0), the hint with the rider's picture (`feload_load_pics(…, 1)`); else the stats state (`0x47C128`) with `feload_load_pics(…, 2)`, which loads the two players' pictures in Multiplayer only (none in Quick Play). Its vtable: setup `0x245890` (`100QPStat`, or `103MPStat` in Multiplayer with `0x246C88` for players 0 and 1, each with thread 0), transition in `0x245970` (the progress as `%3d%%` into `%`, as the hint's), object made `0x2459E0` (`feload_qpstat_object` outside Multiplayer). **The totals are the last run's statistics**, not a profile's: `0x1552E0(Score, slot)` is `Score + 0x20 + slot × 0xB0`, the block `score_submit` copies from the trick object (`trick+0xFC`, 0xAC bytes) as a human crosses the line ([backend.md](backend.md), *The run's statistics*); the slot is NewPlayer's first used one. The objects by name: `results_rider` the character's full name (`0x14EE58`); `results_ranking` `kT_OVRCMNLevelNum` with `stats_average_level`; `results_knockdown` `+0x2C`, `results_wipeouts` `+0x28`, `results_ubertricks` `+0x18`, `results_ubergrinds` `+0x20`, `results_handplants` `+0x0C`, `results_best combo` `+0x88`, each `%d` (`0x4A2588`) through `0x3A09E0` (the text's key cleared, `ui_text_set_lines`); `results_grabtime` the float `+0x48` truncated to whole seconds, its minutes and seconds as `%02.0f:%02.0f` (`0x47BA98`) through `ui_text_set_raw`. Read from PCSX2's memory after a run (the Score interface at `0xA335F0`, so the block at `0xA33610`): spins 8,820°, flips 9,000°, `+0x18` 4, `+0x20` 2, `+0x28` 7, `+0x2C` 0, `+0x0C` 0, `+0x48` 16.6 s, `+0x88` 5.

## The memory card and the saves

### The manager (`MCManager`)

`mcman_get` (`0x23C6E0`; the game's accessor `0x227FC8`, 86 callers in the front end) makes it once (0x74C bytes, `mcman_new` `0x242160`, gp−0x49C). The front end's card states tick it (`mcman_tick`, `0x23D4F0`) and enter its states (vtable `+0x0C`, `mcman_set_state` `0x23CE10`).

| Field | |
|---|---|
| `+0x00`–`+0xB0` | 45 callbacks the front end sets (progress, results, questions); defaults do nothing or return 0 or 1 (`0x244738`–`0x244750`) |
| `+0xB4` | **the kind of save**: 0 replay, 1 profile (game), 2 settings |
| `+0xB8` | the tick's mode (0 full, 1 polling only) |
| `+0xEC` | per kind: 4, 6, 1 (how many saves of that kind, probably) |
| `+0xF8` | the save's slot |
| `+0xFC` | the profile's slot (its name for the title) |
| `+0x108` | a wait in ticks (90, 120, 60) |
| `+0x110`, `+0x114` | 1.0 and a rate (gp floats), set by many states: a timer |
| `+0x130` | **the state** |
| `+0x1B4` | the search pattern (`%s-%s*`) |
| `+0x234` | the save's title |
| `+0x338`, `+0x33C` | a port scan in progress, ticks to the next |
| `+0x344` | two port records of 0xE0 bytes (`+0x35C` + port × 0xE0 the card's name) |
| `+0x428`, `+0x42C`, `+0x430` | the port in use, the port found, the port scanned |
| `+0x434` | the device (`memcard_ps2_create`), a large vtable of card operations |
| `+0x748` | the vtable `0x47C628` (`+0x0C` set state, `+0x14` destroy) |

**Starting a job** (`mc_begin(manager, kind)`, `0x23C7C8`, from the front end): the kind, a reset, the device's file size (**a replay 0x80000 bytes, a profile 0x9B61, the settings 0xCCC**), and the search pattern `BESLES-51697-` + the kind's name + `*`. `mc_save_profile` (`0x241178`) builds the profile's buffer and writes it under its name (`0x240ED8`: the device's write, the size at `+0xE4`, the busy flag gp−0x498).

**The tick** (`mcman_tick_states`, `0x23D6B0`): nothing in state 1; otherwise the device's poll, then in states 7 and 0x1D the slot and card checks (`+0xCC`–`+0xD8`); a change of card on the port being watched is noticed: its record is cleared or refreshed (`0x241FA0`), and for the port in use the front end's callbacks are asked (`+0x64`–`+0x88`) or state 0x31 entered; every 5 ticks, in the idle and error states, the ports are scanned for a card and a newly found one becomes the port in use (`0x23F9F8`); then the state's own step (`0x23E3D0` … `0x240E08`, states 2–0x38; read 2026-10-11 for the start, the scans, a save and a load, below; the rest not one by one).

**The states read** (2026-10-11; the device's calls by vtable slot: `+0x5C` busy with an operation, `+0x24C` its error, `+0x21C(slot)` a file there, `+0x20C(slot)` that file corrupt, `+0x6C` the files the last scan named, `+0x8C` the newest, `+0x1BC` a card with room…). **The start** (`mcman_start`, `0x241258`): the port scan's fields cleared, `+0x338` = 1, state 2 written straight (no enter, so no wait of its own), the device polled. **2** (`0x23E3D0`): `+0x108` counted down, then 3. **3** (`0x23E418`): once the device is idle, by the card's state (`0x241BB0`, the flags `+0x43C`) to 5 (none), 0x27 (unformatted, with `+0x120`), 0x38, 0x31, 0x1D, 6 or 7 (`+0x1BC`, `+0x1D4`, `+0x19C`, `+0x1DC`: present, formatted, its checks). **0x31–0x36** (`0x23E140`…`0x23E3C8`): each waits for the device, then 0x31 → 0x32, 0x33 (the scan: its enter starts the device's listing `+0x3C` with the pattern, or 0x35 when busy) → 0x34, 0x35 → 0x33, 0x36 → by the port's card (`+0x1A4`) the callback `+0x98` or `+0x9C`; **0x37** and **0x38** (`0x23E298`, `0x23E300`) wait for the device and the callback `+0x6C`, then 3, or the card's state again (`0x23E908`, `0x241F28`). **A save**: **0xD** (`0x23F1E0`; its enter titles the save, `+0x10C` = 0): a sound file in the slot goes to 0xF, else 0xE (its enter makes the directory, `+0x54`) which waits and goes to 0xF, or 0x14 on an error; **0xF** (its enter names the file `%s-%s%04d`, opens it for writing `+0x11C`, `+0x118` = 1) waits, then 0x10, or 0x37/0x14 on an error; **0x10** (`0x23F3D0`): the progress `+0x10C` = written / size, then 0x11 (its enter calls `+0x00`, `+0x108` = 60); **0x11** (`0x23F450`): `+0x108` counted down; while the write runs (`+0x154` 1) more is asked of the client (`+0x04` with what's left), and once all is written (`0x23CAF8`, `+0x08`) 0x12; an error `0x241058(…, 1)`; **0x12** (`0x23FA90`): `+0x108` counted down, at 0 `+0x0C` and 0x13 (done). **A load**: **0x1F** (its enter: the timer, the device's read `+0x74` of the slot into `+0x234`, `+0x10C` = 0, `+0xE8` = 0x4D, the callback `+0x14`): 0x20, or 0x24 and `+0x2C` on an error; **0x20** (`0x240008`; its enter `+0x108` = 60, `+0x18`): counted down, the progress the device's `+0x94` / size; while reading more is taken (`+0x1C`), at the end the client checks it (`+0x20`): good, 0x21 (`0x23C948`), else the file marked (`+0x144`) and `0x241118`; **0x21** (`0x2404A8`) and **0x22** (`0x23FDD8`): the rest of `+0x108` counted down, then 0x23 and `+0x28` (loaded); an error 0x24 and `+0x2C`. So a save or a load holds its busy message about 60 ticks, the device's own time apart.

**What the player reads** (`mc_status_text` `0x241CF0` by state; `mc_error_text` `0x2415E8` by port; the port's number through `mc_port_name`):

| States | Text |
|---|---|
| 0, 2, 3, 6, 7, 0xD, 0x1D, 0x31–0x36 | `kT_MEMFECheckingCardPS2` |
| 4 | `kT_MEMOVNotDetectedPS2` |
| 0xA, 0xB, 0x27, 0x28 | `kT_MEMFormattingPS2` |
| 0xF–0x12 | `kT_MEMOVSaveSavingPS2NGC` |
| 0x19, 0x1A, 0x2C | `kT_MEMDeletingPS2` |
| 0x1F–0x22 | `kT_MEMOVLoadingPS2NGC` |

The error for a port: no card, or a card that isn't a PS2 memory card, `kT_MEMOVNotDetectedPS2`; unformatted `kT_MEMOVNotFormattedPS2`; otherwise the card's own name, or `kT_MEMMemDevicePS2`.

### The files

The save's directory name is **`BESLES-51697-` + kind + number** (`%s-%s%04d`; `mc_product_code` `0x241978`, `mc_type_name` `0x241C18`): `REP` + slot + 1 for replays, `GAM` + slot + 1 for profiles, **`SET0001`** for the settings. The title shown in the browser is `SSX 3 %s` with `kT_MEMFileNameReplay`, the player's name, or `kT_OVGameOptions` (`mc_set_title`, `0x23CC88`); the icon comes from `data/icon`. The list labels are `REP1`, `GAM1`… (`mc_slot_label`).

**The checksum** of both saves is **CRC-16/ARC** (the reflected polynomial 0xA001, table `0x450C18`, `crc16_arc` `0x3E5EB8`) over every byte but the last four, started at **0xFBEA**, stored as a 32-bit word (its high half 0).

**A profile** (0x9B61 bytes, `save_profile_build` `0x1529C0`, [backend.md](backend.md)):

| Offset | |
|---|---|
| `0x0000` | the slot's name, 12 bytes (`0x535520` + slot × 0x1C) |
| `0x000C` | the profile's ten character records, 10 × 0xF88 bytes ([backend.md](backend.md), *The character save*) |
| `0x9B5C` | a byte: the slot's `+0x11` |
| `0x9B5D` | the checksum (unaligned) |

After the name, the bank and the byte are copied, and before the checksum, the NewPlayer, BAGT, Mission, Score and Stats interfaces run their `+0x14` (re-read 2026-10-10: the order in the decompile; `+0x14` is what `save_profile_load` runs after copying a bank in, the working copies reloaded from the bank, `stats_load`), so what is saved is the bank as last committed. **Loading** (`save_profile_load`, `0x152E50`; from `fe_memcard_on_loaded`): nothing unless the checksum matches; then the name to the slot, the bank in (each record's word `+0x288`, the outfit index pointer, kept across the copy), the slot's `+0x11`, NewPlayer, Stats and BAGT `+0x14`, and each record's outfits rebuilt (`0x151628`). Ported: `ssx3_save::Profile` (`to_card`, `from_card`), `ssx3_save::Global` for the settings below, kept in a card file (`ssx3-game --save`).

**The settings** (0xCCC bytes, `save_settings_build` `0x1527C8`):

| Offset | |
|---|---|
| `0x000` | the options block (`0x535298`, 0x288 bytes) |
| `0x288` | the records (`0x535618`, 0xA28 bytes) |
| `0xCB0` | six words, one per player slot: bit 0 the slot's `+0x10` bit 1, bits 1–8 its byte `+0x13`; **bits 9–31 are whatever was on the stack** (the code keeps them) |
| `0xCC8` | the checksum |

`save_global_load` reads it back ([backend.md](backend.md)) and applies the language (`0x228AC0`, `0x228C50`). A replay's contents come from the replay object (not read).

## The Luno VM's set-up

**There is no registration at run time.** The 111 natives are a static table (`0x441B38`, [scripts.md](scripts.md)) that only `luno_run` refers to; no code adds to it, and Luno has no modules. `GameModule` and `FEModule` are the game manager's modes (above, [main.md](main.md)), and `LunoVMRegister` is the allocation tag of a call's registers. The only modules loaded at run time are the IOP's (`0x228F28`: USB, the keyboard, the network adapter and online play's drivers).

What the luno area holds besides the VM:
- **Tables** (`luno_table_alloc`, `0x224E98`): a handle of 0x14 bytes (`LunoTable`: `+0x08` a reference count, `+0x0C` the slot mask, `+0x10` the slots) and n slots of 32 bytes (`TableData`), entries of class `cLunoTableEntry` (vtable `0x4794D0`, destructor `0x2267B0`). References are counted (`luno_tableref_assign`, `0x2250B0`); a value going nil releases its table (`luno_value_release`, `0x225BD8`).
- **Saving values** (`luno_value_save` `0x225C30`, the load `0x225CE8`; tables `0x225828`, `0x2259F0`; functions `0x224C48`, `0x224CC0`): the scripts' state goes into the game's saved state.
- **`add`** (`luno_value_add`, `0x226670`): mixed integer and float takes the left operand's type, so integer + float truncates the float; other mixes give nil (the static nil value `0x4C8A98`).
- **The static initialiser** (`luno_static_init`, `0x225E30`, from `.ctors`): a table of 4-float rows at `0x4C8718` (what reads it not followed) and the nil value.

## The command line (`game_parse_args`, `0x227C38`)

`-track <path>` (the base name, into the game manager's `+0xCC`), `-username`, `-password` (`+0xC4`, `+0xC8`), `-realfe` (`+0x60` = 1, the full front end; [main.md](main.md)), `-nohud` (gp+0x1468), `-autolobby` (`+0x74`).

## Corrections to other files

- [main.md](main.md): the game manager's `+0x38` is the load's progress (its first float the percentage, 0–100), not a fade. The GameModule's "dozen embedded state objects (ids 3–11)" are sixteen states numbered 1–16; the numbers in the constructor are each state's next state. `+0x60` is set by `-realfe`.
- [scripts.md](scripts.md): `StartlightBegin` is skipped for race kinds 4–6 (Free Ride, Time Challenge, Points Challenge), not "mission modes"; it fires from state 3's enter, `StartgateOpen` from its tick.
- [race.md](race.md): the event's state at gp−0x4A0 is the `GameModeMan` (above).
- [ui.md](ui.md): the GameModule's `+0x28` is the `Replay`; its word being 0 or ≥ 10 means no replay is playing (the pause test), not the start sequence.

## Open questions

- ~~Who sets the states' `+0x08` and gp−0x9F4~~: `ov_flow_tick` (`0x20D018`) sets the current state's `+0x08` when gp−0x9F4 is 2, which `ov_after_close` leaves after the pre-race screen's choice; the overlays' handlers set gp−0x9F4 ([ui.md](ui.md), *After an overlay closes*).
- The NIS manager (gp−0x84C; data area, `0x278xxx`–`0x27Axxx`): its channels and sequence numbers (0x10, 0x11, 0x16, 0x17, 0x1D–0x1F…).
- States 8 and 9: no request for them was found.
- ~~After a transport to Happiness a rider left alone reaches state 5 within some 7 s~~ (resolved 2026-10-11): the track path's finish event finishes a rider only in the race-like set-ups (`rider_track_event`, `0x10E5D8`, [race.md](race.md): the kind byte 0–3, a challenge with the `GameModeMan`'s `+0x98`, the event record's id 1 or 5–13, or outside World Circuit). World Circuit's free ride on the back country (14–16) never finishes at a line; the port finished every rider at its course's line. Ported: `ssx3_race::event::finishes_at_line`, `Race::finish_line` (set each tick from the set-up by `ssx3-game`'s `ui/hud.rs`). So free ride does finish on events 1 (Metro-City) and 5–13 (the slope styles, big airs and half pipes), whose finish leads to state 5, its results, and the transport map.
- The memory card's per-state steps (`0x23E3D0`–`0x240E08`) and the front end's callbacks: the exact order of checks, prompts and overwrites the player meets.
- The replay save's layout.
- Three uncalled near-copies of the GameModule tick's steps (`0x244918`–`0x244D38`, `0x244FF0`–`0x245088`).

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x220D80`–`0x222470` (84) | — | skim | UI state classes' out-of-line constructors (`uistate_new` `0x39DDF0`, then the class's vtable and fields) and destructors (the base vtable `0x474A48`, then `0x39DEE0`): the front end's and overlays' states, vtables `0x471AE8`–`0x473110` (`+0x0C`). One pair checked (`0x221C38`, `0x221C60`). |
| `0x2224E8` | — | read | Returns 0: what a call of a nil value yields ([scripts.md](scripts.md), op `0x1B`). |
| `0x2224F0` | — | read | Returns its argument (a value's address); used by `luno_run` and the challenges' put-away. |
| `0x224C48` | — | skim | Saves a function value (type 5) to a stream (from `luno_value_save`). |
| `0x224CC0` | — | skim | Loads a function value (from `0x225CE8`). |
| `0x224D48` | — | skim | Frees a table's entries (from `0x224F78`). |
| `0x224DE8` | — | skim | A new table (`luno_table_alloc`, 32 slots); scripts.md's `newtable`. |
| `0x224E38` | — | skim | Releases a table reference (the count `+0x08`; at 0, `0x224F78`). |
| `0x224E98` | luno_table_alloc | read | A table: a 0x14-byte handle (tag `LunoTable`; `+0x08` references, 1; `+0x0C` the slot mask, n − 1; `+0x10` the slots) and n slots of 32 bytes (tag `TableData`, preceded by the count), each an entry with the vtable `0x4794D0` (`cLunoTableEntry`) at `+0x1C`. |
| `0x224F78` | — | skim | Destroys a table whose count reached 0 (`0x224D48`, then the handle). |
| `0x224FB0` | — | skim | Loads a table's contents from a stream (from the script manager's state load, `0x30BA48`). |
| `0x2250B0` | luno_tableref_assign | read | Assigns a table reference: releases the old (destroying it at 0), takes the new (count + 1). 26 callers. |
| `0x225128` | — | skim | Releases two values (`luno_value_release` twice); no callers found. |
| `0x225290` | — | skim | `gettable` ([scripts.md](scripts.md)). |
| `0x225380` | — | skim | `settable` ([scripts.md](scripts.md)); makes `cLunoTableEntry`s. |
| `0x225828` | — | skim | Saves a table (its entries' keys and values) to a stream. |
| `0x2259F0` | — | skim | Loads a table from a stream (values through `0x225CE8`). |
| `0x225BD8` | luno_value_release | read | A value goes nil: a table's reference is released first; bit 0 of the flags frees the value itself. |
| `0x225C30` | luno_value_save | read | Writes a value: its type (4 bytes), then a function (`0x224C48`), a table (`0x225828`) or the 4-byte payload. |
| `0x225CE8` | — | skim | Reads a value back (the reverse of `luno_value_save`). |
| `0x225E30` | luno_static_init | read | The file's static initialiser (from `.ctors` through `0x226838`; `0x226858` the destructor): fills a table of 4-float rows at `0x4C8718`–`0x4C8AA0` (1.0, 0.5, 0 and gp-relative constants; what reads it not followed) and clears the static nil value at `0x4C8A98`. |
| `0x226648`–`0x226668` (4) | — | read | Value accessors: `0x226648` sets (data, type); `0x226658`, `0x226660`, `0x226668` return the payload's address as an integer, a float, a kind. |
| `0x226670` | luno_value_add | read | `add`: integer + integer, float + float, kind + kind keep the type; float + integer gives a float, integer + float an integer (the float truncated); anything else is nil (`0x4C8A98`). |
| `0x2267B0` | — | skim | `cLunoTableEntry`'s destructor (vtable `0x4794D0` `+0x0C`): releases the key and the value. |
| `0x226838`–`0x226858` (2) | — | read | Static constructor and destructor stubs: `luno_static_init(1 or 0, 0xFFFF)`. |
| `0x227C38` | game_parse_args | read | The command line: `-track <path>` (the base name, no directory or extension, into the manager's `+0xCC`), `-username`, `-password` (`+0xC4`, `+0xC8`), `-realfe` (`+0x60` = 1: the full front end), `-nohud` (`+0x64` = 0; gp+0x1468 set), `-autolobby` (`+0x74` = 1). |
| `0x227FC8` | — | skim | The memory card manager (`mcman_get`); 86 callers in the front end. |
| `0x227FE8` | — | skim | `0x23C728` (no callers found). |
| `0x228008` | — | skim | The game manager's shutdown (`+0x24`): back end, front end's async manager, the game-mode manager's delete (`0x237FC0`), audio and world triggers. |
| `0x228318` | — | skim | The game's resident data: `data/audio/music.big`, `music2.big`, `audio.big`, `speech.big`, `data/scripts/scdat.big` (`ScriptEngine`), the input maps (`data/config/input.map`, `input2.map`), the fonts (`fefont`, `hudfont`), the anim map and database; the world trigger manager ([worldpainter.md](worldpainter.md)). |
| `0x228AC0` | — | skim | The front end's locale (tag `FELocale`), from the options' language; from `save_global_load` and `0x228318`. |
| `0x228C00` | — | skim | Taken by a pointer: frees the audio and the world trigger manager (`wtrig_manager_destroy`). |
| `0x228C50` | — | skim | Applies the language and options read from the settings save (from `save_global_load`, the options screen). |
| `0x228F28` | — | skim | Loads the IOP modules for online play and the USB keyboard: `USBD.IRX`, `USBKB.IRX`, `DEV9.IRX`, `INET.IRX`, `NETCNF.IRX`, `INETCTL.IRX`, `SMAP.IRX`, `PPP.IRX`, `PPPOE.IRX`, `LIBNET.IRX`, `DRTYSCKF.IRX`, `LGAUD.IRX`, `VOIPF.IRX`. |
| `0x229268` | — | skim | Deletes the 2D crowd manager (from the GameModule's leave). |
| `0x229388`–`0x229488` (3) | — | skim | Crowd helpers: clear the lists (`0x229388`), a location unloaded (`0x2293F8`, from `0x230350`), the restart's reset (`0x229488`). |
| `0x229B80` | — | skim | A crowd list's reset (3 callers). |
| `0x229E10` | — | skim | World draw-list code ([render.md](render.md): `0x229E10`–`0x22C820`). |
| `0x229E48` | — | skim | Restores the crowds from the game's saved state (from `0x26D918`). |
| `0x229F70` | — | skim | An empty step in the view cull (from `world_draw_view_cull`). |
| `0x22C820` | — | skim | World draw-list code ([render.md](render.md)). |
| `0x22CCD8`–`0x22CD30` (3) | — | skim | The section manager's constructor (tag `SectionMan`, 0x1D4 bytes; `+0x1B0` the GameModule), destructor, reset. |
| `0x22CE98` | section_stream_event | read, ported | Native 68's zone streaming ([scripts.md](scripts.md)) and the transport's: as `section_load_event`, but the event's sections are only queued (`0x22D3C8`), `+0x1C0` = 0 (no blocking load) and the change begins (`section_change_start`; *The event change*). |
| `0x22D078` | section_load_event | read | Loads an event's sections (below): every section but its own, 43 and 44–48 is unloaded (`0x22D588`), its list is loaded (`0x22D468`), `+0x1BC` = the event, `+0x1C0` = 1; start 7 means the event's own start kind (`0x442424`). |
| `0x22D268` | section_event_in | read, ported | Whether an event's sections, sky and word 3 are all in (the load loops on it; state 11's phase 0). |
| `0x22D630`, `0x22D658` | section_change_start, section_change_load | read, ported | The event change begun (`+0x1B4` 1) or loaded (0 → 3, 1 → 3, 2 → 4), with a kind (*The event change*). |
| `0x22D3C8` | section_request_load | ported | A section asked for without activation (skipped when its record's location is −1): 0 or 7 → 3, 5 → 1; queued (`0x22E288`). |
| `0x22D468` | section_request_activate | ported | A section asked for and activated: 0, 3 or 7 → 4 (a blocking load); 6 → 8; 1 or 5 → 2 with `zones_location_activate` at once; queued. |
| `0x22D588` | section_request_unload | ported | A section let go: 1, 2 or 6 → 5; 3 → 0; queued. 4 and 8 (blocking loads) aren't cancelled. |
| `0x22D6B8` | section_enter_event | read, ported | `(section manager, entry)`, native 67's (`RaceRideState`, [scripts.md](scripts.md)): only in World Circuit (`0x535611` 0) free ride (`0x535610` 4) with the event loaded (`+0x1BC`) outside the back country (14–16) and an entry other than 1; then the back end's mode 0 and, with the GameModule racing (state 4): `0x12B180` on the riders' manager (`trick_stats_reset`, `score_update_bests_wc`) and its `+0x0C` cleared; NewRace's kind and type by the entry (2 race 0/0; 3 slope style 1/1; 4 big air 2/3; 5 half pipe 3/2; 6 rival time challenge 5/4; any other kept; a back-country event loaded kind 4 type 12, unreachable past the test), committed; `gamemode_select` with the type; state 1 with parameter 1, not at once. Ported: `Flow::enter_event` (the port loads the event's race: [deviations](../deviations.md)). |
| `0x236070` | gamestate_teleport_tick | read, ported | State 15's tick: state 1, parameter 0. |
| `0x22D8C8` | section_tick | ported | Streams the queued sections (below) and sets the stream budget. |
| `0x22DE48` | section_sky_loaded | ported | A sky section loaded (area type 4): it becomes the pending sky (`+0x1AC`), flagged (`+0x1A8`), and is asked for (`0x22D468`) if it isn't already the pending one. |
| `0x22DE88` | section_sky_swap | ported | With a pending sky and the start's leave (`+0x1A4`): every other sky section (44–48) unloaded (`0x22D588`), the SkyBox given the sky's location unless it shows it ([render.md](render.md), *The sky*); the three fields cleared. |
| `0x27A7A8` | nis_in_flight | read, ported | The NIS's playing channel is 1 and its first entry the transport's flight (situations 0xC–0xE, 0x12–0x14). State 10's enter keeps it (`+0x1C`); `Cinematics::in_flight`. |
| `0x22DF40` | section_event_ready | read | An event's sections are in: the GameModule goes to state 11 at once, the race setup's event becomes `+0x1BC`, gp−0x1F38 = 1, the setup is committed, and state 10's start sequence runs beside it (`gamemodule_request_side_state`). |
| `0x22DFC0` | — | read | `gamemodule_side_state_done` on the GameModule. |
| `0x22DFE0` | section_change_restart | read, ported | The change's end: the event's codes (`0x22E170`), the riders' manager `+0x2C`(3) only with `+0x1CC` (set by the uncalled `0x22E108`), then state 10 not at once. |
| `0x22E088` | `event_own_section_id` | read | `(manager, event)`: the id word (`0x441D6C` + 16 × section, the location the stream gave the section) of the event's own section, the first of its list (`0x442098` + 0x28 × event: word 4 of the event's record at `0x442088`, whose word 2 is the sky; Snow Jam's list 0, 37, 40). For `fx_view_step`'s location during a NIS ([effects.md](effects.md)). |
| `0x22E068` | section_in | read | A section in state 1 or 2. |
| `0x22E108` | — | read | No callers: `+0x1CC` = 1 and `section_load_event(…, 7)` of NewRace's event. |
| `0x22E0D0`–`0x22E350` (10) | — | skim | Section lists and lookups: `0x22E0D0` a section's index by its id (50 when none); `0x22E170` per-peak codes (`APBR1`…`EPBR1`); `0x22E338`, `0x22E350` the request queue. |
| `0x22E540`–`0x22E910` (6) | — | skim | The GameViewMan's methods (the players' views, built by `cam_list_players_new`: the cameras at `+0x04`…, their count `+0x10`): `0x22E540` before every state's enter; `0x22E830` each camera's view update (view `+0x1C`); `0x22E910` `gameviews_streamed_in` (read: every camera's `+0xB4`); `0x22E8A8` `gameviews_stream_prefetch` (read: `cam_stream_prefetch` for each camera, [camera.md](camera.md)); `0x22E7B8` a restart. The wait they make: [loading.md](loading.md), *The race waits for the views*. |
| `0x22E958` | gamemodule_new | read | The GameModule (below): the mode base, the dozen state objects with their next states, gp−0x4A8 cleared, the game-state word to kind 0 (`gamestate_flags_set(0)`). |
| `0x22EBB8` | gamemodule_load | read | The race's load (below). |
| `0x22F6A0` | gamemodule_load_world | read | The world's load (below). |
| `0x22FA88` | gamemodule_leave | skim | Destroys what the load built (39 callees: cameras, triggers, audio, objects, crowds, the world…). |
| `0x230040` | gamemodule_enter | read | Entering the race mode: the front end's resources released, the load indicator, the NIS manager, the world's and triggers' resets, `audio_race_enter`, three flags set. |
| `0x2300E0` | — | skim | Online: the countdown's sync (from `gamestate_countdown_enter`). |
| `0x230170` | `race_reset` | read | The restart's reset (from the restart in place, the retry state 13, transport and the dialogs' kind 4): the script manager reset, objects cleared, every instance's flags reset, the replay, the NIS, `cam_race_start`, crowds and particles, the HUD's message 7, `scripts_start`, `challenges_start`, `audio_race_restart_event` ([ui.md](ui.md), *The race's screens in detail*). Ported as `ssx3_hud::flow::Event::Reset` (`crate::ride::restart`: the scripts, the race, the cameras; the replay, message 7 and the race's sounds in `ui/hud.rs`) and `scriptengine_reset`'s stop of both cinematic channels (2026-10-14, `Flow::race_reset`; the idle players aren't the port's); the crowds (`crowd_restart`, `crowd3d_clear`) and the particles (`multiparticles_clear`) not. |
| `0x230298` | `race_restart_in_place` | read, ported | The restart dialog's Yes from the pause menu: `race_reset`, `gamemode_init_handler`, every rider's `+0x2F8` cleared, state 1 with parameter 2 at once, `audio_race_restart`. `ssx3_hud::flow`. |
| `0x230328`–`0x230420` (3) | — | skim | A section loaded, unloaded (`0x230328`, `0x230350`: the crowds told), `0x230420` (from the stream manager). |
| `0x2305B8` | — | skim | From the replay (`0x26F8B0`): the debug menu object's calls. |
| `0x230630` | — | skim | The world's draw: an object group's draw (`0x354B68`; [render.md](render.md)). |
| `0x230688`–`0x230698` (2) | — | read | The GameModule's transition (`+0x5C` + 4i) and splash (`+0x68` + 4i) managers by index. |
| `0x230E88` | gamemodule_may_leave | read, ported | May the race mode go: `GenericStreamPause` (`+0x98`) idle, the mode base's fade done; then the graphics state reset, three globals cleared, the NIS manager released, the load indicator's `0x1F31B8`. |
| `0x230F30` | gamemodule_state_step | read | The state machine's step (below). |
| `0x231240` | gamemodule_set_state | read | `(module, state, parameter, now)`: the request `+0x210`, its parameter `+0x21C`; with `now`, a step at once. 22 callers. |
| `0x231268` | gamemodule_request_side_state | read | `+0x208` = the state whose side hooks should run. |
| `0x231270` | — | skim | No callers found. |
| `0x2312C8` | gamemodule_side_state_done | read | No side state pending and the running one's `+0x44` says done (true when none). |
| `0x231310` | — | skim | `gamestate_go_next` on a state (from the finish overlay, `0x1E80E0`). |
| `0x231338` | gamemodule_save_state | read | Saves the GameModule into the game's saved state: the flag and snow managers (`+0x70`, `+0x74`, vtable `+0x64`), `+0x214`, `+0x218`, `+0x210`, `+0x21C`, then each state's own save. |
| `0x2314C0` | gamemodule_load_state | read | The reverse; the current and previous state objects found again from their numbers. |
| `0x231AA8` | `gamemodule_pause_allowed` | read | Whether Start may pause offline and the pause menu offer more than Return: no state 1, 5, 10 or 14 current or requested, and the cinematic allows it (`0x278AC8`; [ui.md](ui.md), *The pause in detail*). |
| `0x231B40` | — | skim | No callers found. |
| `0x231C60`–`0x231D08` (5) | — | read | The mode base (below): `0x231C60` a loading screen's may-leave (the load at 100 %, then the base's), `0x231CA0` its tick, `mode_base_new`, `mode_base_may_leave`, `mode_base_tick`. |
| `0x231D50` | `mode_fade_draw` | read, ported | The mode base's fade (*The loading screens*). |
| `0x231F70` | — | read | The load indicator's spin: its phase `+0x00` gains gp−0x51A8 a tick, kept in [0, 1). |
| `0x231FB0` | `load_indicator_draw` | read, ported | The load indicator (*The loading screens*). |
| `0x232318` | — | skim | PreStartScreen's constructor (the first mode). |
| `0x2323E0`–`0x232A18` (20) | — | skim | The plain loading modes' methods (vtables `0x47D388` PreStartScreen, `0x47D340` InitLoadScreen, `0x47D2F8` PreGameLoadScreen, `0x47D2B0` PreFELoad): each tick spins and fades the load indicator (in by gp−0x5188, out by gp−0x518C a tick) and, with no next mode pending, asks for the next: InitLoadScreen → StartScreen (`0x2324C0`), PreGameLoadScreen → cGameLoadScreen (`0x232868`), PreFELoad → FELoad (`0x232940`); their draws, loads, destructors. PreGameLoadScreen's and PreFELoad's tick, may-leave and draw read and ported (*The loading screens*; `pregameload_tick`, `pregameload_draw`). |
| `0x232A60` | startscreen_load | read | StartScreen: `data/ui/su`, its input (`GLUIInput`), and the front end's memory card state (`cFEStateMemCard`, 0x248 bytes, `0x186A78`) pushed unless `+0x18`: the boot's card check. |
| `0x232B70`–`0x232C80` (5) | — | skim | StartScreen's enter, may-leave (`mode_base_may_leave`), tick (the UI's tick, the base's, `+0x14` counts), leave (the UI engine destroyed), draw. |
| `0x232CF8` | gameloadscreen_load | read | cGameLoadScreen (`data/ui/gl`): `cGameLoadStateOutLodge` when gp−0x1718 is set (cleared) or a World Circuit challenge; else Quick Play / Multiplayer or a challenge get `cGameLoadState` (with pictures), World Circuit `cGameLoadStateConquer`. |
| `0x232F20` | gameloadscreen_load_pics | read | Multiplayer: both players' character pictures (`data/ui/charpic.big`, `|%s%s.ssh` by the names at `0x442528`, tag `CharaPics`); else the course picture (`data/ui/courspic.big`, `|%s.ssh` by event, `0x442550`; events past 16 use 0). |
| `0x233138`, `0x2331A0`, `0x233268`, `0x2332E0` | `gameloadscreen_enter`, —, `gameloadscreen_draw`, `gameloadscreen_tick` | read, ported | cGameLoadScreen's enter, may-leave, draw, tick (*The loading screens*). |
| `0x2331C0` | — | skim | cGameLoadScreen's leave. |
| `0x233310` | feload_load | read | FELoad (`data/ui/fl`): `cFELoadStateInLodge` when gp−0x172C is 0x27; else `cFELoadHintState` (a hint, with the character pictures) after World Circuit or an unfinished event, the multiplayer stats state (vtable `0x47C128`, `103MPStat`) after a finished Quick Play or Multiplayer event. |
| `0x233518` | `feload_load_pics` | read, ported (1) | FELoad's character pictures: 1 the rider's (`|<name>_flat.ssh`), 2 both Multiplayer players' (`_small_flat`). |
| `0x2337A0`, `0x2338D0`, `0x233948` | `feload_enter`, —, — | read, ported | FELoad's enter, draw, tick. |
| `0x233808` | — | skim | FELoad's leave. |
| `0x233978` | gamestate_go_next | read | A state asks for its next state (`+0x00`, parameter `+0x04`), unless it is 0. Ported: `ssx3_hud::flow`. |
| `0x2339A8` | — | skim | Requests a side state (no callers found). |
| `0x2339C8` | gamestate_base_save | read | A state's common fields to the saved state (15 callers). |
| `0x233A00` | gamestate_base_load | read | And back. |
| `0x233A38` | gamestate_restart_enter | read | State 6's enter: state 10 (the start again). |
| `0x233A60` | — | skim | State 6's leave (vtable `0x47D0E0` `+0x3C`, 8 bytes; not a Ghidra function). |
| `0x233A68`–`0x233AC8` (4) | — | skim | States 6 and 8: save and load (the common fields). |
| `0x233AE8` | — | read | State 5's constructor: next 7, phase 2. |
| `0x233B28` | gamestate_finish_enter | read | State 5 (below). |
| `0x233BB0` | gamestate_finish_tick | read | State 5 (below). |
| `0x233EE0` | gamestate_finish_leave | read | State 5 (below). |
| `0x233F90`–`0x233FF8` (2) | — | skim | State 5's save and load. |
| `0x234060` | — | read | State 1's constructor: next 2. |
| `0x2340A8` | gamestate_setup_enter | read | State 1 (below). |
| `0x234288` | gamestate_setup_tick | read | State 1 (below). |
| `0x234628` | gamestate_setup_leave | read | State 1 (below). |
| `0x2347E8` | gamestate_setup_nis_mode | read | The NIS manager's mode (`+0x550`): 2 starts sequences on both channels; 1 sets `+0x14`. |
| `0x234868`–`0x234908` (2) | — | skim | State 1's save and load. |
| `0x2349A8` | gamestate_countdown_enter | read | State 3 (below). |
| `0x234AC0` | — | skim | Calls a named script handler by hash on the current location's table, when it has one ([scripts.md](scripts.md), `0x309AF8`, `0x309B78`). |
| `0x234B40` | gamestate_countdown_tick | read | State 3 (below). |
| `0x234CB8`–`0x234CD8` (2) | — | skim | State 3's save and load. |
| `0x234CF8` | gamestate_racing_enter | read | State 4 (below). |
| `0x234D90`–`0x234DB0` (2) | — | skim | State 4's save and load. |
| `0x234DD0` | — | read | State 10's constructor: next 4, phase 5 (idle). |
| `0x234E18` | gamestate_start_side_begin | read | State 10's side sequence, begun (below). |
| `0x234F58` | gamestate_start_side_tick | read | Its tick (below). |
| `0x235448` | gamestate_start_side_end | read | Its end: the NIS manager stopped, phase 5. |
| `0x235488` | — | read | Its done test: phase 5. |
| `0x235498` | gamestate_start_enter | read | State 10 (below). |
| `0x2356D0` | gamestate_start_tick | read | State 10 (below). |
| `0x235740` | gamestate_start_leave | read | State 10 (below). |
| `0x235868`–`0x2358F0` (2) | — | skim | State 10's save and load. |
| `0x235978` | gamestate_retry_enter | read | State 13 (below). |
| `0x235BA0` | gamestate_retry_tick | read | State 13 (below). |
| `0x235DF8` | — | skim | State 13's leave. |
| `0x235E20`–`0x235EA8` (2) | — | skim | State 13's save and load. |
| `0x235F30` | gamestate_teleport_enter | read | State 15 (below). |
| `0x236070` | — | read | State 15's tick: state 1 at once. |
| `0x2360A0`–`0x2360C0` (2) | — | skim | State 15's save and load. |
| `0x2360E0` | — | read | State 14's constructor: next 4, `+0x18` = 23. |
| `0x236128` | gamestate_transport_enter | read, ported (not its cinematics) | State 14 (below). |
| `0x2362F0` | gamestate_transport_tick | read, ported (phase 2's stream by a load) | State 14 (below). |
| `0x236600`–`0x2366A0` (2) | — | skim | State 14's save and load. |
| `0x236740` | — | read | State 11's constructor: next 10. |
| `0x236778` | gamestate_freeride_enter | read | State 11 (below). |
| `0x236838` | gamestate_freeride_tick | read | State 11 (below). |
| `0x2369C8` | — | skim | State 11's leave: nothing. |
| `0x2369D0`–`0x2369F0` (2) | — | skim | State 11's save and load. |
| `0x236A10` | — | read | State 9's leave: the riders' manager `+0x2C`(3). |
| `0x236A48`–`0x236A68` (2) | — | skim | State 9's save and load. |
| `0x236A88` | gamestate_intro_enter | read | State 2 (below). |
| `0x236B20` | gamestate_intro_tick | read | State 2 (below). |
| `0x236B60` | gamestate_intro_leave | read | State 2 (below). |
| `0x236BB0` | gamestate_intro_end | read | The NIS manager stopped; outside free ride the riders' manager `+0x2C`(3) and its `+0x14` = 1 (the AI on); the race sounds reset. |
| `0x236C38`–`0x236C58` (2) | — | skim | State 2's save and load. |
| `0x236C78` | gamestate_results_enter | read | State 7 (below). |
| `0x236D38` | gamestate_results_tick | read | State 7 (below). |
| `0x236D78` | — | read | State 7's leave: every state on the overlay stack closed (`0x39F390`). |
| `0x236DA0`–`0x236DC0` (2) | — | skim | State 7's save and load. |
| `0x236DE0` | gamestate_finishcam_enter | read | State 12 (below). |
| `0x236E18` | gamestate_finishcam_tick | read | State 12 (below). |
| `0x236E68` | — | skim | State 12's leave. |
| `0x236E80`–`0x236EA0` (2) | — | skim | State 12's save and load. |
| `0x236EC0` | gamestate_replay_enter | read | State 16 (below). |
| `0x236F08` | — | read | State 16's tick: nothing. |
| `0x236F10` | — | read | State 16's leave: the challenge's end, the challenges put away. |
| `0x236F38`–`0x237AC0` (11) | — | skim | Online play's input sync (tag `InputSync`, 0x44 bytes, made by the load when online with the hold and a lead, [network.md](network.md); `0x237290` its per-tick exchange, `0x237828` the ready test, `0x2378A0` the take; `InputSamples`, `SyncedPad`, `SyncedInput` for the riders' controllers, `0x237018`, `0x237158`); `0x237290` the GameModule tick's sync step; `0x237828`, `0x2378A0` the tick's input mapping. |
| `0x237B88`–`0x237BB0` (2) | — | read | The race's own random generator at `0x4C8F48` (the game's kind: `rand_seed` `0x317680`, `0x317730`): `race_rng_seed` (offline the load seeds it with `rand_clock`, online with `rand`), `race_rng_next` (the AI's trick scores, `newrace_ai_score`, and four more). |
| `0x237BD0` | gamemode_man_get | read | The game-mode manager (below). |
| `0x237FC0` | — | skim | Deletes it (the game manager's shutdown). |
| `0x238038` | gamemode_select | read | Picks the handler for an event type (below). |
| `0x2381B0` | gamemode_init_handler | read | The handler's `+0x14` (its set-up), then six words at `0x5360D0` cleared. |
| `0x238220` | — | skim | From the yes/no dialogs (a restart). |
| `0x238230` | `rider_result_submit` | read | A rider's finish (`rider_finish`): the handler's `+0x44` fills its result; unless the event's id is above 0x10 or a replay plays back, `score_submit` with it, then for rider 0 the mountain-mastered milestone, and after the final heat `score_event_finished` ([backend.md](backend.md), *Results and medals*). Ported for the records: `crate::hud` (ssx3-game). |
| `0x2383E8`–`0x238468` (3) | `gamemode_checkpoint`, —, — | read, skim | Forward to the current handler: `gamemode_checkpoint` (`0x2383E8`, its `+0x34`: from `trick_checkpoint` `0x1194C0` and state 10's leave for the challenge kinds, [challenges.md](challenges.md)), `0x238428` (a native), `0x238468` its `+0x4C` (14 callers). |
| `0x2384A8`–`0x238778` (2) | — | skim | Save and load the game-mode manager's fields to a stream; no callers found. |
| `0x238B58` | gmhandler_reset | read | The handlers' common `+0x1C`: the manager's fields cleared (type and handler −1, the heat 0, the characters and times), then the handler's `+0x2C`. |
| `0x238C08`–`0x238C80` (2) | — | read | The handlers' `+0x24` and `+0x2C`: the places (`0x536130`, to 9), `0x536108`, the times (`0x536040`: 0, or 9 for `+0x2C`), the DNF flags (`0x5360A8`) and `0x5360D0` cleared. |
| `0x238CF8` | `gmhandler_trick_setup` | read | The trick events' handler's set-up ([events.md](events.md)). |
| `0x2397C0` | — | skim | Handler 0's `+0x34` (no direct callers). |
| `0x239810` | `gmhandler_trick_seat` | read | Seats the rival and the AI characters for a trick event ([events.md](events.md)). |
| `0x239978` | `gmhandler_trick_ai_scores` | read | The AI's trick scores for each heat ([events.md](events.md)). |
| `0x239BB8`–`0x239C28` (3) | — | skim | Handler 0's `+0x4C`, `+0x54`, `+0x5C`. |
| `0x239C60`–`0x239F48` (3) | `gmhandler_mptrick_setup`, `gmhandler_mptrick_results`, — | read, ported | Handler 9 (multiplayer trick events): set-up, results (`+0x44`), `+0x34` ([gameflow-2.md](gameflow-2.md), [multiplayer.md](multiplayer.md)). |
| `0x239FE0` | `gmhandler_heats_setup` | read, ported | Handler 1's set-up (*Seating*, *World Circuit's heats*; `ssx3_race::event::RaceEvent`). |
| `0x23B048` | `gmhandler_freeride_setup` | read | Handler 2's set-up: the player alone, done from the start ([frontend.md](frontend.md), *World Circuit*). |
| `0x245440`, `0x2455C8` | `gameload_conquer_setup`, `gameload_conquer_transition_in` | read, ported | cGameLoadStateConquer ([frontend.md](frontend.md), *World Circuit*). |
| `0x23A3C8` | `gmhandler_seat_shuffle` | read | Below, *Seating*. |
| `0x23A540` | `gmhandler_seat_heat` | read | Below, *Seating*. |
| `0x23C648` | `race_rng_shuffle` | read | `(list, n)`: 25 swaps of two entries (the counter starts at 24 and runs to 0 inclusive, re-read 2026-10-11), each drawn as `race_rng_next() % n` (unsigned). |
| `0x23AAE8`–`0x23AB28` (3) | — | skim | Handler 1's `+0x3C`, `+0x54`, `+0x5C`. |
| `0x23AB60` | — | skim | Handler 8's set-up (multiplayer races; characters shuffled, `0x23AF80`). |
| `0x23AF10`–`0x23AF48` (2) | — | skim | Handler 8's `+0x54`, `+0x5C`. |
| `0x23AF80` | — | skim | Shuffles characters for handler 8 (`0x23C648`). |
| `0x23B048` | — | skim | Handler 2's set-up (free ride). |
| `0x23B140`–`0x23B4D0` (3) | `gmhandler_time_setup`, `gmhandler_time_results`, `gmhandler_time_split` | read, ported | Handler 4 (time challenges): set-up, results (`+0x44`), `+0x34` the station's split ([challenges.md](challenges.md)). |
| `0x23B598` | `gmhandler_rival_time_setup` | read, ported | Handler 5's set-up (the rival time challenge; its results `race_results_win`; [challenges.md](challenges.md)). |
| `0x23BA70` | `gmhandler_rival_points_setup` | read | Handler 6's set-up (the rival points challenge; results `race_result_score` `0x23BC90`; [challenges.md](challenges.md)). |
| `0x23BFA8` | gmhandler_points_init | read | Handler 7's set-up (points challenges): the challenge's location by type (9: 14 and 5, 10: 15 and 6, 11: 16 and 4 at `+0x68`, `+0x6C`), the tier above the best medal held, its target × 100 (`+0x7C`) and time limit × 60 ticks (`+0x78`), the player's character seated. |
| `0x23C1B0` | — | skim | Handler 7's results (`+0x44`). |
| `0x23C438` | `gmhandler_points_split` | read, ported | Handler 7's `+0x34`: the station's split ([challenges.md](challenges.md)). |
| `0x23C4F0` | gmhandler_pick_characters | read | The handlers' default set-up (`+0x14`): heat 1, the rider count from the setup, the player's character in its slot and the other nine characters, shuffled (`0x23C648`), in the rest; then `+0x24` and the manager's flags. |
| `0x23C648` | — | skim | Shuffles an array of n ints (4 callers). |
| `0x23C6E0` | mcman_get | read | The memory card manager, made on first use (tag `MCManager`, 0x74C bytes, `mcman_new`; gp−0x49C). |
| `0x23C728`–`0x23C7A8` (4) | — | skim | Small accessors of the manager (gp−0x49C): read without making, fields for the front end. |
| `0x23C7C8` | mc_begin | read | Starts work on a kind of save (below): `+0xB4` the kind, the device's file size, the search pattern. |
| `0x23C900`–`0x23CB30` (6) | — | skim | Front-end helpers: a save's index and name for the list, a second pattern (`%s-%s*`, `0x23C9C0`), the current slot. |
| `0x23CB50` | mc_slot_label | read | A slot's label: `REP` or `GAM` and the slot number + 1 (`%s%d`), or the localised `kT_OVGameOptions` for the settings. |
| `0x23CC88` | mc_set_title | read | The save's title (`SSX 3 %s`): a replay `kT_MEMFileNameReplay`, a profile its player's name (`0x147170`), the settings `kT_OVGameOptions`; given to the device (`+0x16C`) and kept at `+0x234`. |
| `0x23CE10` | mcman_set_state | partly read | The manager's vtable `+0x0C`: enters a state (`+0x130`): per state a front-end callback (`+0x00`–`+0xA8`), a device call, a wait (`+0x108`: 90, 120, 60 ticks), or for 0xF the save's name, title and icon (`data/icon`). Partly read: which callback is which. |
| `0x23D448`–`0x23D4C0` (3) | — | skim | Resets (13 callers), creates the PS2 card device (`memcard_ps2_create`, `+0x434`), destroys it. |
| `0x23D4F0` | mcman_tick | read | The manager's tick, from the front end's card states: `+0xB8` 0 the full machine, 1 a light one (`0x23D538`). |
| `0x23D538` | — | skim | The light tick: polls the ports only. |
| `0x23D6B0` | mcman_tick_states | partly read | The full tick (above). Partly read: the device's methods are named from their use only. |
| `0x23E140`–`0x240E28` (62) | — | skim | The states' steps (`0x23E3D0` … `0x240E08`, one per state 2–0x38, from `mcman_tick_states`) and their helpers (`0x23E908`, `0x23E968`, `0x23EA28`). |
| `0x240E88`–`0x241118` (9) | — | skim | Device operations: `0x240ED8` writes (name, data, size into `+0xE4`, the busy flag gp−0x498), and the reads, deletes and lists beside it. |
| `0x241178` | mc_save_profile | read | Saves the current profile: name `BESLES-51697GAM` + slot (below), data and size from the back end's save interface (`0x1527C8`, `0x1529B8`). |
| `0x241258`–`0x241598` (5) | — | skim | Card insertion and port changes (`0x2412D8`, `0x241418`, from the full tick). |
| `0x2415E8` | mc_error_text | read | The error line for a port (below). |
| `0x241800`–`0x2418C8` (3) | — | skim | Free and total space texts (`%d %s`, `Free`, `Total`). |
| `0x241978` | mc_product_code | read | `BESLES-51697`. |
| `0x241998`–`0x241BB0` (3) | — | skim | Port count and port scan helpers. |
| `0x241C18` | mc_type_name | read | Kind 0 `REP`, 1 `GAM`, 2 `SET`. |
| `0x241CA0` | mc_port_name | read | The port's number + 1 into a format (`0x4A2588`). |
| `0x241CF0` | mc_status_text | read | The progress line by state (below). |
| `0x241E88`–`0x241FA0` (4) | — | skim | Per-port records (`+0x344` + port × 0xE0): cleared, updated when a card comes or goes. |
| `0x242160` | mcman_new | read | The manager's fields: 45 callbacks at `+0x00`–`+0xB0` set to stubs, `+0xB4` = 2, two port records of 0xE0 bytes at `+0x344` cleared, the vtable `0x47C628` at `+0x748`. |
| `0x2423A0` | — | skim | The manager's destructor (vtable `+0x14`). |
| `0x2423D8` | — | skim | `OcclusionMan`'s constructor ([render.md](render.md)). |
| `0x2423F0`–`0x242448` (3) | — | read | The occluder manager's destructor (from the GameModule's leave), `occluder_add` and `occluder_remove` (a vis curtain block loaded, unloaded: [render.md](render.md), *Occluders*). |
| `0x242850` | — | read | The occluders' distance comparator ([render.md](render.md)). |
| `0x242888` | `occluder_build_volume` | read | Builds an occluder's four side planes ([render.md](render.md)). |
| `0x242BE8` | — | skim | `GenericStreamPause` (the GameModule's `+0x98`, polled by its may-leave). |
| `0x242C28` | — | skim | A variadic print stub (arguments spilled, nothing done); no callers. |
| `0x242D30` | — | skim | A destructor (`0x317B78`); no callers found. |
| `0x242D90` | — | skim | The static initialiser behind `0x2477E8`: builds the global game manager (`ssx_game_manager_new`) and other globals. |
| `0x243710` | — | skim | The GameModule's destructor. |
| `0x2437C8` | — | skim | SSX's game manager's destructor. |
| `0x243918`–`0x243B08` (10) | — | skim | The modes' destructors (the mode base `0x243918`, PreStartScreen, the loading screens' base, StartScreen, cGameLoadScreen, FELoad). |
| `0x243B58`–`0x243BC0` (9) | — | read | The game states' base (vtable `0x47D138`): destructor and eight empty methods; `+0x44` (side done) returns 1. |
| `0x243BC8`–`0x2440A0` (16) | — | skim | The sixteen states' destructors. |
| `0x244118` | gamestate_flags_set | read | Sets the game-state word from the table by kind and writes the kind at the history's current index (no push). |
| `0x244298`–`0x244400` (10) | — | skim | The race's manager wrappers' methods (vtables `0x47CB38`, `0x47CAC0` VisualEffectsMan, `0x47CA58`) and two InputSync accessors (`0x2442D8`, `0x2442E0`). |
| `0x244408`–`0x244430` (6) | — | skim | The game-mode handlers' default methods (empty). |
| `0x244438`–`0x2445F8` (12) | — | skim | The handlers' destructors and handler 9's `+0x54`, `+0x5C` (`0x2444F8`, `0x244500`). |
| `0x244648`–`0x2446E8` (3) | — | skim | Three string helpers with no callers found. |
| `0x244738`–`0x244758` (5) | — | skim | The memory card manager's default callbacks (nothing; return 0; return 1; return 0) and an empty online hook (`0x244758`, from the finish). |
| `0x244760` | — | skim | No callers found: the view and streaming calls of the tick's step 3. |
| `0x2447B8`–`0x2448F0` (6) | — | skim | The AIVisualEffectsMan and SSXStatsMan wrappers' methods (vtables `0x47C5B0`, `0x47C538`). |
| `0x244918`–`0x244D38` (3) | — | skim | Uncalled near-copies of `gamemodule_tick`'s steps 3–5 (streaming, overlays and pause, the world's groups). |
| `0x244FF0`–`0x245088` (4) | — | skim | No callers found: more pieces of the same (the online step, `0x3F3E88`, `mode_base_tick`). |
| `0x245100`–`0x245AD0` (24) | — | skim | The loading screens' UI states (vtables `0x47C058`–`0x47C468`): `cFELoadStateInLodge` (`117loadinlodge`), the multiplayer stats (`103MPStat`), `cFELoadHintState` (`101QPMPHints`: a hint's title and body, `kT_FEHINTTitle%d`, `kT_FEHINTDES%d`), `cGameLoadStateConquer` (`110ctrl_load`: the controller layout, `CtrlPS2_pro` or `CtrlPS2_default`), `cGameLoadStateOutLodge` (`118loadoutlodge`), `cGameLoadState` (`102MPMatch`, or its single-player screen, and the rankings); each shows the load as `%3d%%` of the manager's `+0x38`. Read 2026-10-10: `cGameLoadState`'s (`0x245128`, `0x245208`, `0x2452A8`, `0x245EB0`; `0x2466C0` Multiplayer only, not ported) and `cFELoadHintState`'s (`0x245660`, `0x2457F0`), ported; `100QPStat`'s (`0x245890`, `0x245970`, `0x2459E0`, `0x247478`) read and ported 2026-10-11 (*The loading screens*). |
| `0x245B40`–`0x245C10` (4) | — | skim | Small methods with no callers found; `0x245C10` a destructor (vtable `0x47D4A8`). |
| `0x245C40` | — | skim | A multiplayer race's load screen text: the location (`Location Text`, `%s-%S`, the peak's name), `Title Multi Race`. |
| `0x245EB0` | — | skim | A Quick Play load screen's text (`Title Quick Race`, `Title Quick SS`, the peak names). |
| `0x2466C0` | — | skim | The load screen's rankings (`00pb`, `ranking00`, `ranking01`, `kT_CMNLvNum`). |
| `0x246C88` | — | skim | The multiplayer stats page (`1 time`, `1knockdowns`, `1wipeouts`, `1tricks`, `1handplants`, `1ubertricks`…). |
| `0x247478` | `feload_qpstat_object` | read, ported | `100QPStat`'s objects from the run's statistics (*The loading screens*). |
| `0x245890`, `0x245970`, `0x2459E0` | `feload_qpstat_setup`, `feload_qpstat_transition_in`, `feload_qpstat_object_made` | read, ported | The stats state's setup, transition in and object made (*The loading screens*). |
| `0x3A09E0` | `ui_text_set_string` | read | A text's key cleared, then `ui_text_set_lines` with the string. |
| `0x2477E8`–`0x247808` (2) | — | skim | Static constructor and destructor stubs (`0x242D90`). |
| `0x247828` | — | skim | The debug menu's render toggles (`Render Toggles Menu`, `AI Frames per Render Frame`, `Display Render Stats`…). |
