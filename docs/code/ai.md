# The AI riders

How the game drives its AI riders, read from the code. The AI writes the same pad words a player's controller gives, and the riding states turn them into a rider's actions ([rider.md](rider.md)); the port's transcription is `ssx3_ride::ai`.

## Paths and events

A location's AI paths come from its path block (`docs/formats/world.md` §6), one runtime path object of 0x40 bytes each (built by `0x26B138`, parsed by `0x269EA8`): `+0x00` event count, `+0x04` events, `+0x08` step count, `+0x0C` start, `+0x1C`/`+0x28` bounding box, `+0x18` steps, `+0x34` its virtual table (`0x480DE8`: `+0x0C` the event query `0x26A7A8`, `+0x14` the junction check `0x26A9B0`). The path manager is a global at `0x4D2DA0`.

**Event types** are converted when read (`0x26A0A0`): a file type's index in the table at `0x444FD0` — −1, 0, 1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 100, 101, 102, 103, 110, 111, 112, 113, 300 — is its runtime type (0–20). The AI reads:

| Runtime | File | Meaning |
|---|---|---|
| 16 | 110 | **Jump**: value >> 4 is the speed to approach at (km/h); bit 1 a spin, bit 0 a flip to prepare, bit 3 hold the crouch to near the end, bit 2 (stored, `machine+0xE20`). The AI crouches at the event's start and jumps at its end. |
| 17 | 111 | **Speed**: the value is a speed (km/h) to keep to. |
| 19 | 113 | **Side**: the value's sign picks a side; the AI pushes a second stick field one way for 60 ticks, then the other. |
| 18, 20 | 112, 300 | **Junctions**: where the AI chooses its path again. |

On Snow Jam (location 8) the 129 AI paths carry 103 jump events, 65 speed events, 207 junctions and some of types 100, 102 and 103.

**Rider fields:** `+0xAB4` the race line (track path), `+0xAB8` the AI path followed, `+0xABC` and `+0xAC0` the paths' cached projection state ("AI path intersect info", "Track path intersect info"), `+0x490` the nearest point on the AI path, `+0x4A0` the target (796 cm ahead on it; copied to `+0x4B0`), `+0x4C0`/`+0x4C4` the distance along it last tick and now, `+0x4C8` the distance off it, `+0x4CC` the heading from the nearest point to the target (the direction the skating push aims for), `+0x4D0`/`+0x4D4` the distance to the finish, `+0x874` set for the player.

**Machine fields** (the AI's state, in the rider's state machine): `+0xDF0` the desired speed, `+0xDF8` the skill (100 in a race), `+0xE10`–`+0xE20` the jump plan, `+0xE38`/`+0xE3C` the spin and flip to prepare (±1), `+0xE40` the side event's counter, `+0xE50`/`+0xE60` the jump's start and end points, `+0xE70` the rival chased, `+0xF38` the strategy's number and `+0xF44` the strategy (a pointer to a member function: the table at `0x43CB20`).

## Each tick

1. **The path** (`rider_ai_path_update`, `0x1125C0`): project onto the AI path (`0x26A360`, using the cached state), target = the point 796 cm further on. If the rider is more than 500 cm off the path, once every 60 ticks, choose a path; otherwise, within 200 cm of the path's end, choose another (not this one); otherwise, at a junction passed this tick, choose. Then the heading to the target, `+0x4CC`.
2. **Choosing a path** (`ai_choose_path`, `0x112A50`): a probe 796 cm ahead along the velocity; the up to six paths near it (`0x26ACE0`); for each not within 200 cm of its end, the score |probe − the path's point 796 cm beyond the probe's projection|² + |rider − that projection|²; the lowest wins (the player is scored differently, through a virtual call).
3. **The controls** (`ai_make_input`, `0x10A768`): the pad words cleared, then by the rider's state: riding `0x10A960`, state 1 `0x10AD78`, crouching `0x10AA70`, 4 `0x10B590`, air `0x10B250`, 6 `0x10B790`, 7 `0x10AED8`, 8 `0x10B750`.

**Riding** (`0x10A960`): a trick button (bit 12) from `0x10D1A0`, grab bits (18/19) from `0x10DBF0`/`0x10DA10`, then the strategy:

| Strategy | Function | What it does |
|---|---|---|
| Jump | `0x1009E0` | Steers to the target. A jump event within 300 cm (`0x10B980`) gives the desired speed; once its start is passed (and the stick isn't at full lock), it plans the jump (`0x10BFA8`) and presses the crouch (0xC000). Otherwise below the desired speed − 138.9 cm/s it tucks and boosts (`0x10C140`); above it + 138.9 it brakes fully. With no jump event, it switches to cruise. |
| Cruise | `0x100680` | Steers to the target. A speed event within 600 cm (`0x10BB18`) gives the desired speed: above it + 138.9, once started, a full brake; below it − 138.9, a tuck (`0x10C0A8`), or a tuck and boost once started. Otherwise a side event (`0x10BBF8`), or a plain tuck, and a boost when the meter is at 0.9 or more, `+0x2F0` is running and the skill is above 50. A jump event ahead switches to the jump strategy; a rival nearby (`0x10BD10`) to chase or the fourth strategy. |
| Chase | `0x100F88` | Races the rider `+0xE70`: well off the line to it, it steers along its path and, slower than the rival, tucks and boosts; nearly lined up behind a slower rival, it switches path (to overtake) and tucks. |
| Revenge (the fourth) | `0x100B90` | Takes revenge on the rider who last hit it: aims 300 cm ahead of it along its travel ([rivals.md](rivals.md)). |

**Steering** (`ai_steer`, `0x100348`): toward the target pulled a tenth of the way back to the path (`0x100610`), the angle to it in the board's frame (its forward and side), × 6.2897; under 0.02 nothing, at most 0.98. Written to the lean field of the pad.

**Tuck** (`0x10C0A8`): the pad's crouch field at 1 below 833 cm/s (30 km/h), else 0.97; none with skill under 20. **Hurry** (`0x10C140`): the same and the boost button held and pressed.

**In the air** (`ai_air`, `0x10B250`): with a landing predicted more than 15 s off for over 30 ticks, it presses `ResetPath`. Otherwise, with T the time to the predicted landing (100 with none), it holds the jump's planned spin and flip (`+0xE38`, `+0xE3C`) on the D-pad fields all the way, and lets go as `ai_air_rotation` (`0x10B0E8`) decides from the air state's times (`air_spin_times`, `air_flip_times`, [tricks.md](tricks.md)): with the hold flag (`+0xE20`) and T < 1, both; otherwise, with a plan (`+0xE10`), each axis is kept while the step under way finishes within T + 0.1 and either one more step does too or this one still needs 0.4 s, and letting go of the flip lets go of the spin as well. A grab (`ai_choose_grab`, `0x10CAD8`, three kinds of choice by the rider) is picked when 0.5 < T and T is under a limit (15 s at first), not during an Uber, and with T > 0.75; it's let go when T falls to `+0xE2C` + 0.3, and Square (the tweak) is held by `+0xE24` or a coin toss `+0xE28`. With the hold flag the stick's `AirAdjRotLR` is held at −1.

**Crouching** (`0x10AA70`): normally holds the jump button while a jump event lies within 50 cm ahead, steering toward its end; with bit 3, until within 50 cm of the event's length from its start. It holds the planned spin and flip on the D-pad fields. Let go, the rider jumps.

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x10A768` | `ai_make_input` | read | Above. |
| `0x10A960` | `ai_ride` | read | Above. |
| `0x10AA70` | `ai_crouch` | read | Above. |
| `0x1009E0` | `ai_strategy_jump` | read | Above. |
| `0x100680` | `ai_strategy_cruise` | read | Above. |
| `0x100F88` | `ai_strategy_chase` | read | Above. |
| `0x100348` | `ai_steer` | read | Above. |
| `0x100610` | `ai_target` | read | The target pulled toward the path. |
| `0x10B980` | `ai_jump_event` | read | A jump event within 300 cm: the desired speed, the flags, whether started, its start and end points. |
| `0x10BB18` | `ai_speed_event` | read | A speed event within 600 cm: the desired speed and whether started. |
| `0x10BBF8` | `ai_side_event` | read | A side event within 50 cm and its sign. |
| `0x10BFA8` | `ai_plan_jump` | read | The jump plan: the spin and flip (random directions), hold-to-end, a trick choice (`0x10C1D0`). |
| `0x10C0A8` | `ai_tuck` | read | Above. |
| `0x10C140` | `ai_hurry` | read | Above. |
| `0x1125C0` | `rider_ai_path_update` | read | Above. |
| `0x112A50` | `ai_choose_path` | read | Above. |
| `0x112588` | — | read | The look-ahead: 796 cm (200 in an unused mode). |
| `0x112180` | `rider_paths_start` | read | At the start: the grid slot's position, the race line and AI path, their projections and the target. |
| `0x111D98` | `rider_machine_restore` | read | Reads a saved rider and machine back from a stream (replays): every sub-object, the state, the paths. |
| `0x26A7A8` | `path_events_in` | read | The events overlapping a range, up to a maximum. |
| `0x26A9B0` | `path_junction_in` | read | Whether a junction event (types 18 or 20) overlaps a range. |
| `0x26A0A0` | `path_read_event` | read | Reads an event, converting its type. |
| `0x269EA8` | `path_read` | read | Reads a path: header items, steps, events. |
| `0x26B138` | `paths_read` | read | Reads all of a block's paths. |
| `0x10B250` | `ai_air` | read | Above. |
| `0x10B0E8` | `ai_air_rotation` | read | Above. |
| `0x10CAD8` | `ai_choose_grab` | skim | The grab choice: three kinds (`0x10C258`/`0x10CF68`, `0x10C320`/`0x10CD20`, `0x10C3B8`/`0x10CBE0`), only with T > 0.75. |
| `0x10BD10`, `0x100B90`, `0x10D1A0`, `0x10DBF0`, `0x10DA10` | `ai_rival`, `ai_strategy_revenge`, `ai_wants_reset`, `ai_attack`, `ai_block` | read | Rivals, revenge, the AI's own reset, punches and blocks: [rivals.md](rivals.md). |
| `0x10C1D0` | — | to read | The trick choice. |

## In the port

`ssx3_ride::ai::Brain` follows the AI paths and events as above, with the jump and cruise strategies, the steering, tuck and hurry. Its departures: the projection searches near the last place instead of using the cached state, the six nearest paths are found by projecting onto all, the rival strategies and side events are left out, and in the air the spin and flip are held as the game's AI holds them (`Brain::air`, with the landing predicted at the takeoff) while a stand-in picks the grab (one shoulder button per rider, held from more than a second before the landing, let go 0.4 s before it). The race's AI riders, `ride-sim` and the game's autopilot (`--auto`, T) all use it.
