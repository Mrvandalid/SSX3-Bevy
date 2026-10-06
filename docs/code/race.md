# The race and its events

How a race ends and is scored, and how an event's heats follow one another. The race object is `[[gp−0x848] + 0x84] + 0xC` (`ctx+0xC`): `+0x08` the game tick, `+0x0C` the race's elapsed ticks, `+0x28` the riders, `+0x40` the human players (`+0x7C` of them; each player's rider at its `+0x18`), `+0x80` the rider count − 1.

**The end** (`race_over`, `0x12A250`): the race is over once every human player has a finish time (`Rider+0x470` ≥ 0). The AI riders still on the course don't hold it up; with no human player it's over at once.

**Results** (the event class's method, per rider: `race_results`, `0x23A638`, for heats). A rider's time goes into the heat's row (`+0x58` + (heat − 1) × 0x28 + rider × 4, in ticks): its finish time (`Rider+0x478`), or 360,000 if it didn't finish (`+0x480`, flagged at `0x5360A8`). Once the race is over, for the human player: every rider still racing (`+0x470` < 0) gets a projected time (`rider_projected_time`, `0x122D78`): the elapsed ticks + the distance left (`+0x4D0`) at the average speed so far ((the course length `+0x4D8` − the distance left) / the elapsed ticks), or at (30 − its grid slot) cm a tick (`+0x6C0` vtable `+0x3C`) if that's faster. The times are ranked (`0x238AD0`, `0x536040` → the places at `0x536130`), and by the player's place (the event's state at `[gp−0x4A0]`, the `GameModeMan` ([gameflow.md](gameflow.md)): `+0x00` the heat, 1–3, `+0x10` the rider count − 1, `+0x70` the next state, `+0x74` the last):
- **First three:** through. The next heat (`+0x70` = heat + 1); `Rider+0x100` = 1 (the finish reaction cheers, [rails.md](rails.md) `rider_reaction`); after the final (heat 3) the event is won (`+0x84` = 1, `+0x70` = 3). Winning by more than 600 ticks in heat 1, 300 in heat 2 or 180 in the final counts for a statistic (`0x147D20`).
- **Otherwise:** the same heat again (`+0x70` = heat; the results object's `+0x08`, `+0x0C` set), `Rider+0x100` = 0; a statistic (`0x147E18`) in heat 1, in heat 2 placed 5th or 6th, in the final placed last (6th).
- After the final the event is done (`+0x9C` = 1). A reward value goes to the player's object (`+0x40` → `+0x18` → `+0x2F8`) for first or second place (`gp−0x5164`, `gp−0x5160`), else 0.

Every rider's `Rider+0x100` is set to 1 when it restarts (`rider_restart`, `0x11D390`); only the human player's is changed by the results, so the AI riders' stays 1 and their finish reaction is the cheer (kind 1). (An earlier reading had the AI riders' at 0; the port follows the game.)

`0x23B7A0` is a race kind where only first place counts (`+0x100` = 1 for a win with no DNF), `0x23ACD8` the time race's (below). The score events: `0x239108` (heats ranked by the run score `trick+0x198`, banked when the rider finishes; summed across heats 1 and 2; the first three go through as above) and `0x23BC90`; a rider still on the course is projected (`rider_projected_score`, `0x122E50`): (score + 1) + max(0, distance left − 1,000) × (score + 1) / max(distance covered, 1).

## The riders' manager

The race object (`ctx+0xC`) is the riders' manager built by the GameModule (`riders_new`, `0x1286A0`; vtable `0x458088` at `+0xCC`: `+0x0C` delete, `+0x14` reset, `+0x1C` `riders_tick`, `+0x24` draw `0x1291E0`, `+0x2C` restart in a state, `+0x34` create the players, `+0x3C`/`+0x44` save and restore). Its fields: `+0x00` the race state wanted and `+0x04` the current one, `+0x98` its state object and `+0x9C` the old one; `+0x08` the tick; `+0x0C` the race's elapsed ticks; `+0x10` AI riders created, `+0x14` AI riders run and drawn; `+0x18` the finish countdown (−1 none) and `+0x1C` the start countdown; `+0x20` two characters for the actors; `+0x28` the riders (count `+0x78`): the players' machines at `+0x40` (count `+0x7C`), the AI's at `+0x48` (`+0x80`), the actors' at `+0x5C` (`+0x84`, run when `+0x8C`), a mission rider's at `+0x70` (`+0x88`); `+0x74` the ranking mode (1 by distance, 2 by score); `+0x94` the actors wanted; `+0xA4` the `FocusMan` (0x8E0 bytes: the points that wake the world's instances, one per rider, and the instances woken); `+0xA8` the `DangerMan` (0xB60 bytes, the danger list of [scripts.md](scripts.md)).

**The race states** (`race_state_tick`, `0x113C20`, the second call of `riders_tick`): a change of the wanted state leaves the old state object (`+0x14`) and enters the new (`+0x0C`, `race_set_state` `0x113B10`, `race_state_object` `0x113B48`, which also names it at `+0xA0`); then the state's tick (`+0x1C`). The states:

| State | Name | Object | Enter | Tick | Leave |
|---|---|---|---|---|---|
| 1 | GameInit | `+0xAC` | — | to 2 | — |
| 2 | Freeride | `+0xB0` | the AI riders off (`+0x14` 0) | to 5 | — |
| 3 | PreRace | `+0xB4` | the elapsed ticks 0 | waits (the game flow moves it on) | — |
| 4 | Countdown | `+0xBC` | `+0x1C` = 180 | counts it down, then 5 | `+0x1C` 0 |
| 5 | Race | `+0xC0` | the network's `0x258460` | the elapsed ticks + 1; when `race_over`, state 6 and the GameModule's `0x231240(5)` | `0x144068` |
| 6 | EndRace | `+0xC4` | the network's `0x258520` | — | — |
| 7 | Shutdown | `+0xC8` | `riders_clear` | — | — |

**The clock** (`race_clock`, `0x12BB20`, the first call of `riders_tick`, only with `0x534530` set, in Race, or in PreRace with the GameModule's `+0x214` = 3, with the byte `0x535612` at 0 or 4): once a human player has finished and the race isn't over, the others get min(54,180 − the tick, 7,200) ticks (2 minutes) on `+0x18`; when it runs out, or the tick reaches 54,180 (15 min 3 s), every human player still racing is marked DNF (`Rider+0x480` = 1) and finished (`rider_finish`), and the countdown ends (`0x26F778`). Every 60 ticks (when the word at `[ctx+0x28]` is 0 or above 9) a checksum of the riders' positions and rotations plus a random number (`race_checksum` `0x12B420`, `rider_checksum` `0x125AD8`) goes to the network (`0x2589F8`).

**Building the riders.** `riders_reset` (`0x128818`, `+0x14`): the FocusMan and the DangerMan cleared, the counts and lists, state 1, the anim bank (`riders_load_anims`, [anim.md](anim.md)), the players (`riders_create_players`, `0x1298E0`: a 0x1950-byte `Player` machine each, `machine_new_player`, the rider at its `+0xE10`, `Rider+0x86C` and `+0x870` = the player's index, the profile and pad into the machine's `+0xDF0`/`+0xDF4`, the FocusBox and the trick object, the cheats `rider_apply_cheats`, the meter 0, set-up stepped), then `riders_restart(1)`. The game flow adds the AI (`riders_create_ai`, `0x129E20`: `0x535604` riders in all, 0x1A90-byte `ComputerRider` machines, `Rider+0x86C` = the index in the list, the character set in the BE, `+0x870` −1, `ai_set_be_level`, `ai_init`, `ai_apply_cheats`), the actors (`riders_create_actors`, `0x129FF8`: `ComputerActorRider`s with `+0x878` set, not racing) and a mission rider (`riders_create_mission_rider`, `0x129C00`: a `MissionRider` drawn at half scale). `riders_restart` (`0x1297C8`): the tick 0, the elapsed ticks 0 (with the flag), the countdowns −1 and 0, and the AI riders (every rider with the flag; the vtable's `+0x4C`) and the mission rider back through set-up state 7 (`rider_restart`, [rider.md](rider.md)).

**The cheats** (`rider_apply_cheats`, `0x12B498`, for a player; `ai_apply_cheats`, `0x12B698`, for an AI rider, without the per-player word): the global flags at `0x5302D0` and the player's word at `0x5302B8` + slot × 0xC: the drain mode `+0x304` 3 (global bit 3: the meter frozen), 0 (bit 0: always full), else 1, or 2 with the player's bit 5; `rider_meter_start`; the player's bit 3 starts the meter full (`+0xB24`); global bit 4 sets the meter mask `+0xB28` to 2; the player's bit 4 turns the Uber levels off, else global bit 1 on (`rider_set_uber_levels`); the player's bit 0 sets the recover difficulty `+0xB20` to 2; `+0xB30` from `0x14F818`; the stat points `+0xB34` 1 (story mode with the player's bit 1) or 8 (`0x534534`); the player's bit 2 halves the points (`trick+0x1C4` 0.5); the player's word +4 is the starting points (`trick_set_base`).

**The race line and the finish** (`rider_track_update`, `0x112338`, each tick from `rider_step_touch_and_tick`): the rider is projected onto its track path (`Rider+0xAB4`, `track_project` `0x112FB0`), giving the distance to the finish `+0x4D0` (the path's length − the distance along it) and the path's events between last tick's distance (`+0x4D4`) and this one (up to 12 at `+0x4DC`, count `+0x59C`); passing below the checkpoint distances of the path manager (`0x4D2DB8`, up to six) calls `rider_checkpoint` (`0x10E558`: `+0xE8` = the place, and in game mode `0x535612` = 1 the BE's checkpoint message). It chooses another track path (`track_choose`, `0x1127F0`: the geometric score of `ai_choose_path` among the three track paths near the probe) when more than 500 cm off it on a 60th tick, within 200 cm of its end (not this one), or at a junction passed. Each event newly in range and each one left goes to `rider_track_event` (`0x10E5D8`): **type 1 finishes the rider** (`rider_finish`, when not finished yet) in the race-like modes (game modes 0–3, modes 5 and 6 with the set-up's `+0x98`, event kinds 1 and 5–13, or a sub-mode); type 11 is recorded (`0x2707D8`).

**The places** (`rider_places`, `0x10F998`, every 6 ticks with a ranking mode and every rider set up): by distance the key is −(distance to the finish + place × 20 cm), so a rider must be 20 cm a place ahead to pass; by score the run score (`trick+0x198`); actors last. Each rider's place goes to `+0xEC`; a change plays `sound_place_change` with the riders ahead and behind ([sound.md](sound.md)).

**Retiring** (`race_retire_players`, `0x12B340`, from the pause menu's quit): in the Race state, each human player with its own view who hasn't finished more than 10 s ago is marked DNF and finished. `rider_time_limit` (`0x125228`, [rider.md](rider.md)) ends a run at the event's time limit.

## The port

The port's race line (`line::race_line`) chains the pieces from the start slots' by the gap from one's end to the next's start in x and y (location 6's last piece starts 21 m below a drop); a rider finishes on passing the last piece's finish event (`Course::finish_line`), and where the pieces have none the race doesn't end, as in the game. `Race::results` (`ssx3_ride::race`): over when the player has finished (with no player, when everyone has), riders still racing projected as above, fastest first; the HUD lists them, projected times starred. The port runs one race, not an event's heats.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x12A250` | `race_over` | read | Above. |
| `0x122D78` | `rider_projected_time` | read | Above. |
| `0x122E50` | `rider_projected_score` | read | Above. |
| `0x113130` | — | read | `Rider+0x4D8`, the course length along the rider's path. |
| `0x23A638` | `race_results` | read | Heats. Above. |
| `0x23B7A0` | `race_results_win` | skim | First place only. |
| `0x239108` | `score_results` | read | Score heats. Above. |
| `0x23ACD8` | `race_result_time` | read | A time race's result for rider k (its slot `race+0x28` + 4k): unless the race is over and the rider's controller (`+0x6C0` vtable `+0x4C`) says otherwise, its finish time (`Rider+0x478`), or 360,000 ticks with the DNF flag `+0x480`, into the results (`0x536040`; the DNF marks `0x5360A8`). Once the race is over (`race_over`): every rider still racing (`+0x470` < 0) but k gets its projected time (`rider_projected_time`), the results are ranked (`0x238AD0(GameModeMan, 10)`), rider k placed past third (`0x536130[k]` > 2) has its cheer flag `+0x100` cleared, and the GameModeMan's `+0x9C` is set. |
| `0x23BC90` | `race_result_score` | read | A score event's result for rider k: unless DNF, its run score (`trick+0x198`, from the trick object `Rider+0x790`'s block `+0xFC`–`+0x1A4`), else 0 and the DNF mark. Once the race is over: the back end's interface 0; in mode 2 (`0x535611`: two players) ranked (`0x238A48(GameModeMan, 2)`) and the loser's cheer flag cleared; else every rider still racing gets its projected score (`rider_projected_score`), the ranking, and the player (the first used slot) cheers (`+0x100` = 1) and goes through (`GameModeMan+0x84` = 1, `+0x74` takes `+0x70`, `+0x70` cleared) only with first place and no DNF; else its cheer flag is cleared. |
| `0x238AD0`, `0x238A48` | — | skim | Rank the times (for 10 riders) and the scores. |
| `0x1286A0`, `0x1287B8` | `riders_new`, `riders_delete` | read | The manager (*The riders' manager*): its state objects and vtable, the FocusMan and the DangerMan; deleting clears the riders first. |
| `0x128818` | `riders_reset` | read | Above. |
| `0x129768`, `0x1297C8` | `riders_restart_in`, `riders_restart` | read | The FocusMan and DangerMan cleared and a state entered, then `riders_restart(1)`; `riders_restart` (above), restarting each rider whose vtable `+0x4C` says so, or all with the flag, with a statistic (`0x154AC8`). |
| `0x1298E0`, `0x129E20`, `0x129FF8`, `0x129C00` | `riders_create_players`, `riders_create_ai`, `riders_create_actors`, `riders_create_mission_rider` | read | Above. |
| `0x125C70` | `machine_new_player` | read | A player's (or mission rider's) machine: with the flag, the rider built at `+0xE10` and every effect pointed at it; `rider_machine_construct`; the player's vtables (`+0x6E8` `0x457F60`, `+0x6D0` `0x459790`, `+0x6C0` `0x457FA8`), the controller `0x457F38` (`+0xC` `player_make_input`, `+0x14`/`+0x1C` save and restore, `0x128660`/`0x128680`), `+0xDF4`, `+0xDFC`, `+0xE00` 0, `Rider+0x874` 1, `+0xDF8` from `0x26FD98`. |
| `0x125EB8` | — | skim | The player machine's destructor (the effects, the rider, the tumble object; 6 KB inlined). |
| `0x12B090` | `riders_clear` | read | Shutdown's entry: a statistic per rider (`0x154AC8`), the players' machines deleted (`+0x6C0` `+0x0C`), the AI, actors and mission rider deleted (`0x12AF68`, `0x12AE38`, `0x12AED0`), the counts 0, the anim bank freed (`0x12B200`). |
| `0x12AE38`, `0x12AED0`, `0x12AF68`, `0x12B000`, `0x12B030`, `0x12B060` | — | read | Delete the AI riders, the actors, the mission rider (each `+0x6C0` `+0x0C` with 3, the lists and counts adjusted); the last three after `0x10F3B8`. |
| `0x128958`, `0x128998`, `0x1289F0`, `0x128A10`, `0x128AC0` | — | read | The game flow's helpers: AI riders created (and the mission rider gone); actors wanted (unless `0x535611`); `riders_restart(0)`; the same with the ranking off; a mission rider and a restart. |
| `0x128A48` | `race_set_ranking` | read | `+0x74` = the mode; with one, each rider's place `+0xEC` = its index, else 0. |
| `0x128660`, `0x128680` | — | read | The player controller's save and restore (`rider_machine_save`/`_restore`). |
| `0x1291E0` | `riders_draw` | read | The manager's draw: the AI riders' appear delays armed (`+0x888` = the frame + 4); the riders gathered (players, AI when on, actors when on; in split screen with a mission rider only one); each one's visibility (`rider_visible`), lighting, model (`rider_draw`) and shadow, then the effects ([effects.md](effects.md)). |
| `0x129160` | `riders_pose_all` | read | The anim time (scale 1), `rider_pose` and the model's update for every rider. |
| `0x1296F8`, `0x12A180`, `0x11D640` | `riders_setup_step`, `riders_ready`, `rider_ready` | read | One set-up step for the first rider not set up; whether all are (`Rider+0x880` = 7). |
| `0x12A1F0` | — | read | Whether the set-up's character (`ctx+0xC0` table) is one of six at `0x536108`. |
| `0x12A340` | `race_paths_load` | read | Reloads the path manager (`0x26AC28`, `0x26AA98`) on locations below 0x16, for path kind 0 or the kind the mode asks (locations 0x11–0x15: kind 1 in modes 5 and 0xB, 2 in mode 6), and restarts every rider's paths when racing. |
| `0x12A490`, `0x12A4D0`, `0x12A4F0`, `0x12A2B0` | — | read | Path manager calls (`0x26AAC8` below location 0x16, `0x26AB10`); `rider_paths_start` for every rider. |
| `0x12A768` | `riders_line_up` | read | No caller: lines the riders up 1,000 cm apart back from the first path's start, physics mode 0, `+0x47C` = (k + 1) × 3,600, facing along it. |
| `0x12A998`, `0x12AA78`, `0x12AB20`, `0x12ABD0`, `0x12AC48`, `0x12ACF8`, `0x12ADC0`, `0x11C0E0` | — | skim | The AI riders' appear delays (`Rider+0x884`, `+0x888` against the renderer's frame count) and set-up checks for the game flow. |
| `0x12B180` | — | read | A statistic per rider (`0x154AC8`) and its trick statistics reset (`0x1175B8`). |
| `0x12B280`, `0x12B200` | `riders_load_anims`, — | read | The anim bank loaded ([anim.md](anim.md)) and freed. |
| `0x12B340` | `race_retire_players` | read | Above. |
| `0x12B498`, `0x12B698` | `rider_apply_cheats`, `ai_apply_cheats` | read | Above. |
| `0x12B7F0`, `0x12B948` | `riders_save`, `riders_restore` | read | 0x28 bytes of the manager and every machine's controller (save `+0x14`, restore `+0x1C`), then the effects (`0x2EEF70`, `0x2EF000`); the restore re-enters the race state. |
| `0x12B788`, `0x12BAC0`, `0x12BAF0` | — | read | `0x120E50` on restore; the actors' two characters (`+0x20`) in and out. |
| `0x113C20`, `0x113B10`, `0x113B48` | `race_state_tick`, `race_set_state`, `race_state_object` | read | Above. |
| `0x113CB8`, `0x113CC0`, `0x113CE0`, `0x113CE8`, `0x113CF0`, `0x113D10`, `0x113D18`, `0x113D28`, `0x113D30`, `0x113D38`, `0x113D48`, `0x113D80`, `0x113D88`, `0x113DB0`, `0x113E18`, `0x113E40`, `0x113E48`, `0x113E50`, `0x113E70`, `0x113E78` | — | read | The race states' methods (the table above): GameInit's tick `0x113CC0`, Freeride's entry and tick `0x113CE8`, `0x113CF0`, PreRace's entry `0x113D18`, Countdown's entry, tick and leave `0x113D38`, `0x113D48`, `0x113D80`, Race's entry, tick and leave `0x113D88`, `0x113DB0`, `0x144068`, EndRace's entry `0x113E18`, Shutdown's entry `0x113E50`; the rest empty. |
| `0x12BB20`, `0x12B420`, `0x125AD8` | `race_clock`, `race_checksum`, `rider_checksum` | read | Above. |
| `0x112338`, `0x112FB0`, `0x1127F0` | `rider_track_update`, `track_project`, `track_choose` | read | Above. |
| `0x10E5D8`, `0x10E558` | `rider_track_event`, `rider_checkpoint` | read | Above. |
| `0x10F998` | `rider_places` | read | Above. |
| `0x113128` | — | read | The distance to the finish, `Rider+0x4D0`. |
| `0x1125A8`, `0x1125B8` | — | skim | From `rider_ai_path_update`: the target copied (`+0x4A0` to `+0x4B0`); a check answering 0. |
| `0x12C078` | — | read | For the gate: the race in state 5, or the rider finished. |
| `0x101310`, `0x101688` | `danger_new`, `danger_reset` | read | The DangerMan: 64 danger entries of 0x1C bytes from `+0x04` (state 2 when reset, count `+0x704`), the riders' slots (`+0x70C`, 12 bytes each) cleared, a free list of 63 touch nodes of 0x10 bytes (`+0x754`…, head `+0xB54`), the touch list `+0xB58` empty. |
| `0x101900`, `0x101970`, `0x101A10` | `danger_touch_add`, `danger_touch_remove`, `danger_slot` | read | Natives 103 and 104: an instance into the touch list (or its count + 1), out of it (at count 0; an empty list clears the riders' slots); a rider's slot value (for `rider_danger_tick`). |
| `0x101A28` | `octree_collect` | read | A cell's instances passing `0x30A038` into a list, and its eight children's when asked (for `world_activate`). |
| `0x1032C0`, `0x103308`, `0x103358` | `focus_mark`, `focus_drop_location`, `focus_clear` | read | The FocusMan's woken instances (`+0xDC`, count `+0xD8`): one added (flag `+0x08` bit 0x100, bit 0x200 by `+0xD4`), those of a location dropped (byte `+0x78`), all cleared (`+0xD0` −1). |
| `0x1033B0`, `0x1033F8` | `focus_add_point`, `focus_remove_point` | read | A focus point (32 bytes from `+0x10`: its owner and position; count `+0x00`): each rider's FocusBox (`rider_focus_new`) and others (`0x281098`). |
| `0x103480`, `0x103578` | — | skim | The FocusMan to and from a stream. |
| `0x13F8F8`, `0x13FAD8`, `0x13F8B8` | — | skim | A sort used by `world_activate`; an empty varargs stub. |
| `0x1001C8`, `0x1001D0`, `0x1001D8`, `0x100218` | — | skim | The C start-up's stubs: exit, a system call, the exception frame registered and released. |
