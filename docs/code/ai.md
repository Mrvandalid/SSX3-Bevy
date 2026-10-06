# The AI riders

How the game drives its AI riders, read from the code. The AI writes the same pad words a player's controller gives, and the riding states turn them into a rider's actions ([rider.md](rider.md)); the port's transcription is `ssx3_ride::ai`.

## Paths and events

A location's AI paths come from its path block (`docs/formats/world.md` §7), one runtime path object of 0x40 bytes each (built by `0x26B138`, parsed by `0x269EA8`): `+0x00` event count, `+0x04` events, `+0x08` step count, `+0x0C` start, `+0x1C`/`+0x28` bounding box, `+0x18` steps, `+0x34` its virtual table (`0x480DE8`: `+0x0C` the event query `0x26A7A8`, `+0x14` the junction check `0x26A9B0`). The path manager is a global at `0x4D2DA0`.

**Event types** are converted when read (`0x26A0A0`): a file type's index in the table at `0x444FD0` — −1, 0, 1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 100, 101, 102, 103, 110, 111, 112, 113, 300 — is its runtime type (0–20). The AI reads:

| Runtime | File | Meaning |
|---|---|---|
| 16 | 110 | **Jump**: value >> 4 is the speed to approach at (km/h); bit 1 a spin, bit 0 a flip to prepare, bit 3 hold the crouch to near the end, bit 2 (stored, `machine+0xE20`). The AI crouches at the event's start and jumps at its end. |
| 17 | 111 | **Speed**: the value is a speed (km/h) to keep to. |
| 19 | 113 | **Side**: an event overlapping the last tick's distance along (`Rider+0x4C0`) to 50 cm past this tick's (`ai_side_event`; every event lookup of the AI takes this range, out to its reach: 50 cm here and crouching, 300 for jumps, 600 for speed events); cruising, the AI pushes the press stick (`BoardPress`, pad word 1 bits 6–11) one way for 60 ticks (`+0xE40` counting down, then −1), then the other: the nose first for a positive value, else the tail; no tuck meanwhile (on courses 6, 11, 30, 35, 42 and 48). |
| 18, 20 | 112, 300 | **Junctions**: where the AI chooses its path again. |

On Snow Jam (location 8) the 129 AI paths carry 103 jump events, 65 speed events, 207 junctions and some of types 100, 102 and 103.

**Rider fields:** `+0xAB4` the race line (track path), `+0xAB8` the AI path followed, `+0xABC` and `+0xAC0` the paths' cached projection state ("AI path intersect info", "Track path intersect info"), `+0x490` the nearest point on the AI path, `+0x4A0` the target (796 cm ahead on it; copied to `+0x4B0`), `+0x4C0`/`+0x4C4` the distance along it last tick and now, `+0x4C8` the distance off it, `+0x4CC` the heading from the nearest point to the target (the direction the skating push aims for), `+0x4D0`/`+0x4D4` the distance to the finish, `+0x874` set for the player.

**Machine fields** (the AI's state, in the rider's state machine): `+0xDF0` the desired speed, `+0xDF8` the skill (100 in a race), `+0xE10`–`+0xE20` the jump plan, `+0xE38`/`+0xE3C` the spin and flip to prepare (±1), `+0xE40` the side event's counter, `+0xE50`/`+0xE60` the jump's start and end points, `+0xE70` the rival chased, `+0xF38` the strategy's number and `+0xF44` the strategy (a pointer to a member function: the table at `0x43CB20`).

## Each tick

1. **The path** (`rider_ai_path_update`, `0x1125C0`, from `rider_step_touch_and_tick` after the physics, for every rider, the player too; the lookahead `0x112588` is 796, 200 only when `0x1125B8`, which returns 0, says so): project onto the AI path (`0x26A360`, using the cached state), target = the point 796 cm further on. If the rider is more than 500 cm off the path, once every 60 ticks, choose a path; otherwise, within 200 cm of the path's end, choose another (not this one); otherwise, at a junction passed this tick, choose. Then the heading to the target, `+0x4CC`.
2. **Choosing a path** (`ai_choose_path`, `0x112A50`): a probe 796 cm ahead along the velocity; the up to six paths near it (`0x26ACE0`); for each not within 200 cm of its end (and not the current one when choosing at its end): **an AI rider** (the `+0x6C0` vtable's `+0x4C` true) scores it by its preference (`ai_path_score`, the vtable's `+0xA4`, below) and **the highest wins**, a win by the current path counting as no change; any other rider (the player, whose own path the riding code tracks the same way) takes the geometric score |probe − the path's point 796 cm beyond the probe's projection|² + |rider − that projection|², the lowest winning. (An earlier reading had these the other way round.)

**The AI's path preference** (`ai_path_score`, `0x10D410`). A path's flags word (`+0x38`) holds a speed class c (bits 7–9), a kind k (bits 4–6), three lane flags b₃ b₂ b₁ (bits 3–1) and a special flag (bit 0). The lane weight w (`ai_path_weight`, `0x10D870`) depends on the rider's lane class (`machine+0xE00`, set by `ai_init` through `ai_path_class`, `0x10C450`): class 0 needs b₃, 1 needs b₂, 2 needs b₁, any other needs (b₃ = b₂) = b₁; then w = (4 − b₃ − b₂ − b₁) × 33.3, and a path failing its lane scores 0. The class by grid slot and the heat (`ai_init`, `0x10C758`, reads the event runner's `+0x00`, [gameflow.md](gameflow.md)): slots 1–2 class 1 in heats 1 and 2, else 2; slot 3 class 0 in heat 1, else 1; slot 4 class 0 in heats 1 and 2, else 1; slot 5 class 0 (event types 4 and 5, the rival challenges, set every class to 0 and 2; cheat bit 2 of `0x5302D0` to 2 for slots 1–2, else 1). A special path scores 0 unless `machine+0xE04` (slot 1 in the final, heat 3). Every race outside World Circuit is heat 3 (trace 5, a Quick Play race: the game's 109 path changes of its AI riders, scored from the game's own positions and the others' paths, come out as the game chose in 105 with heat 3, 61 with heat 1). With the speed v in km/h and the class's threshold (1: 20, 2: 40, 3: 60, 4: 80, 5: 100, 6: 120, else 0), a kind-0 path refuses a rider faster than it and a kind-3 path one slower (score 0). Then, with d the probe's distance from the path: beyond 5,000 cm −1; a path carried by the rider's revenge target (`Rider+0xF0`, `+0xF8`, the target's `+0xAB8`) 100 outright; else the sum of max(0, 100 − 1.6×10⁻⁵ d²) / 4.4, k / 66, the crowding (100 with no other AI rider on it, 25 with one, 0 with more, `riders_on_path` `0x10FC30`) / 4.4, w / 22, 22.7 for a special path with `+0xE04`, and with `+0xE08` (game modes 1, 5 and 6) a random 0–9. So the AI keeps to its lane's lines, spreads out over the paths, follows whoever it is out to get, and in the race modes adds a little noise. The port's AI scores paths geometrically.
3. **The controls** (`ai_make_input`, `0x10A768`): the pad words cleared, then by the rider's state (and in any state but the air, 5, the grab's slack `+0xE34` cleared, so each air starts at 15 s): riding `0x10A960`, state 1 `0x10AD78`, crouching `0x10AA70`, 4 `0x10B590`, air `0x10B250`, 6 `0x10B790`, 7 `0x10AED8`, 8 `0x10B750`.

**Riding** (`0x10A960`): a trick button (bit 12) from `0x10D1A0`, grab bits (18/19) from `0x10DBF0`/`0x10DA10`, then the strategy:

| Strategy | Function | What it does |
|---|---|---|
| Jump | `0x1009E0` | Steers to the target. A jump event out to 300 cm (`ai_jump_event`, `0x10B980`) gives the desired speed (`+0xDF0`, written whenever a lookup finds its event: this one, `ai_speed_event` `0x10BB18`, from the cruise, chase, revenge and grind too, the speed event first in the cruise; nothing else writes it after `ai_gate`'s stick, so until an event it holds that); once its start is passed, with the distance off the path under 10,000 cm and the stick short of full lock, it plans the jump (`0x10BFA8`, each such tick) and presses the crouch (0xC000). Otherwise below the desired speed − 138.9 cm/s it tucks and boosts (`0x10C140`); above it + 138.9 it brakes fully. With no jump event, it switches to cruise. |
| Cruise | `0x100680` | Steers to the target. A speed event within 600 cm (`0x10BB18`) gives the desired speed: above it + 138.9, once started, a full brake; below it − 138.9, a tuck (`0x10C0A8`), or a tuck and boost once started. Otherwise a side event (`0x10BBF8`), or a plain tuck, and a boost when the meter is at 0.9 or more, `+0x2F0` is running and the skill is above 50. A jump event ahead switches to the jump strategy; a rival nearby (`0x10BD10`) to chase or the fourth strategy. |
| Chase | `0x100F88` | Races the rider `+0xE70`: well off the line to it, it steers along its path and, slower than the rival, tucks and boosts; nearly lined up behind a slower rival, it switches path (to overtake) and tucks. |
| Revenge (the fourth) | `0x100B90` | Takes revenge on the rider who last hit it: aims 300 cm ahead of it along its travel ([rivals.md](rivals.md)). |

**Steering** (`ai_steer`, `0x100348`): toward the target pulled a tenth of the way back to the path (`0x100610`), the angle to it in the board's frame (its forward and side), × 6.2897; under 0.02 nothing, at most 0.98. Written to the lean field of the pad.

**Tuck** (`0x10C0A8`): the pad's crouch field at 1 below 833 cm/s (30 km/h), else 0.97; none with skill under 20. **Hurry** (`0x10C140`): the same and the boost button held and pressed.

**In the air** (`ai_air`, `0x10B250`, state 5 only): T is the predictor's time left (`+0x98` − `+0xA0`) once it has found the landing or given up (status `+0xAC` 1 or 3), else 100. Found more than 15 s off for over 30 ticks in a row (`Rider+0x484`), it presses `ResetPath` and nothing else. Otherwise a sloppy rider skips the rotation's let-go; a careful one it holds the jump's planned spin and flip (`+0xE38`, `+0xE3C`) on the D-pad fields all the way, and lets go as `ai_air_rotation` (`0x10B0E8`) decides from the air state's times (`air_spin_times`, `air_flip_times`, [tricks.md](tricks.md)): with the hold flag (`+0xE20`) and T < 1, both; otherwise, with a plan (`+0xE10`), each axis is kept while the step under way finishes within T + 0.1 and either one more step does too or this one still needs 0.4 s, and letting go of the flip lets go of the spin as well. A grab (`ai_choose_grab`, `0x10CAD8`, three kinds of choice by the rider) is picked when 0.5 < T and T is under a limit (15 s at first), not during an Uber, and with T > 0.75; it's let go when T falls to `+0xE2C` + 0.3, and Square (the tweak) is held by `+0xE24` or a coin toss `+0xE28`. With the hold flag the stick's `AirAdjRotLR` is held at −1.

**Crouching** (`ai_crouch`, `0x10AA70`): `BoostHeld` while the speed is under the desired speed (`+0xDF0`) − 138.9; with the hold-to-end flag (`+0xE1C`, the event's bit 3) the jump held while the rider is nearer the event's start point (`+0xE50`) than its length less 50 cm (`+0xE60`), and nothing else; otherwise the jump held while a jump event overlaps the last tick's distance to 50 cm past this one's, steering toward its end less half the offset from the path, and the planned spin and flip (`+0xE38`, `+0xE3C`) on the D-pad fields whether held or not. Let go, the rider jumps.

**Pressing** (`ai_press`, `0x10AD78`, state 1): steers to the target (`ai_steer`); with a side event 50 cm ahead, `BoardPress` full one way (−1 for a positive event, else +1) and `RailBalance` twice the rider's `+0x1A8` (within ±1, beyond `gp−0x7E2C`); with none, the press stick let go.

**At the gate** (`ai_gate`, `0x10B790`, state 6): with t = 180 − the game tick (the ticks to the start) and k its grid slot (`+0x6C0` slot `+0x3C`): slots up to 3 push the stick forward (+1) once t < 33 − 10 (k − 1); otherwise slots up to 2 pull it back (−1) once t < 72; otherwise every 20th game tick a new stick: `rand()` (all 32 bits, as an unsigned float) × 0.01, then a second draw whose low bit clear negates it, kept at `+0xDF0` and packed each tick as (int)(v × 31) & 0x3F. In the EE's arithmetic (toward zero) a number that large keeps few low bits, so the field is mostly 0 (at rest), now and then ±8–32; the trace's rocks follow this, and round-to-nearest would not. It runs in every tick of state 6: the countdown (game tick 0 draws), and still while pushing off after the start and back after a reset (t then negative: slots 1–3 forward, 4 and 5 drawing), though its stick isn't read pushing off. Ported (`race::ai_gate`, `fpu`).

**Skill presets** (`ai_set_skill`, `0x10C4F8`, from `ai_init` `0x10C758` by the rider's grid slot 1–5; `ai_init` also sets the lane class `+0xE00`, `+0xE04` and `+0xE08` above): the skill `+0xDF8` and trick skill `+0xDFC` (stored / 100): slot 1 100 and 0.869, 2 80.4 and 0.796, 3 51.0 and 0.689, 4 46.6 and 0.568, 5 14.0 and 0.424; the rubber band's distances `Rider+0xDC`/`+0xE0` (−50,000 and 50,000 cm in a race's memory: `riders_rows_tick`, [rivals.md](rivals.md), resets them to those values every 6 ticks, so the presets never hold) and its mode `+0xE4` (0 for slot 1, else 1). Other tables (`0x4566B0`, `0x4566D0`) by the game mode, and a cheat flag (`0x5302D0` bit 2: 100, 1, mode 2). The skill gates the tuck (none under 20) and the cruise's boost (above 50, with the meter at 0.9 or more and the trick level's timer running).

**The rubber band** (`ai_time_scale`, `0x10DEF0`, each tick from `ai_make_input`): against the player (the first row marked `+0x04`), with the band on (`+0xE4`), in a race, and more than 500 m from the finish (`+0x4D0`): with the player's distance left minus its own beyond `+0xE0` (the AI more than 500 m ahead) and mode 1 or 3, 0.909 / ((lead − 500 m) / 500 m + 1); below `+0xDC` (more than 500 m behind) with mode 2 or 3, 1.1 × ((gap − dc) / dc + 1); else 1. The rider's time scale `+0x300` (its steps' dt × it) eases toward it by 0.05/s (`0x120090`).

**Its tricks in the air** (`ai_air`): the jump plan (`ai_plan_jump`) leaves no grab, the hold flag, and a sloppy flag `+0xE14` set unless a roll under the trick skill (`0x10C1D0`); a fall off a lip (state 4's controller `ai_fall`, `0x10B590`, every tick of that state, with T as `ai_air`'s but 0 with no landing yet) plans no grab, a spin either way with more than 1 s of air (a draw), a flip with more than 3 s (another), and marks the first air tick (`+0xE18`, which sets the slack `+0xE34` to the time left). A careful rider (not sloppy): with no grab, more than 0.5 s of air and less than the slack (15 s at first), and not in an Uber, it chooses (`ai_choose_grab`); with the hold flag and under 1 s it lets go; otherwise it lets go once the time left is within the grab's lead (`+0xE2C`) + 0.3 s, or (not an Uber) 2 s after choosing. A sloppy rider, with no flip on the D-pad and no grab, takes a grab at random, tweaked half the time, and holds it (so it lands in the grab and crashes). The tweak button is held for a tweak or Uber.

**The grab choice** (`ai_choose_grab`, `0x10CAD8`, more than 0.75 s left): an Uber (Ubers allowed, as in a race, the event not type 14, a roll under the trick skill: `ai_may_uber`, `0x10C258`, which rolls whether or not the timer runs; `0x10CF68`: only with the trick level's timer running, among the grabs with an Uber for the character and level, the least chosen whose Uber's marker 2 plus the start's marker 1 (at the grab rate) come before the landing), else a tweak (a roll under trick skill × 70 + 30: `0x10C320`; `0x10CD20`: grabs 1–14, skipping those with an Uber while the timer runs, the least chosen whose tweak's marker 2 plus the start's marker 1 fit), else a plain grab (under × 40 + 60: `0x10C3B8`; `0x10CBE0`: one at random, if its start's marker 2 fits). Its lead is the anim's marker 2 − marker 1, the slack the time left over. Counts per grab at `+0xE7C`, `+0xEF4`, `+0xEB8`.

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
| `0x10B980` | `ai_jump_event` | read | The first jump event overlapping the last tick's distance along to 300 cm past this one's: the desired speed (written only when found), the flags, whether started, its start and end points (`+0xE50`, `+0xE60`). |
| `0x10BB18` | `ai_speed_event` | read | The first speed event overlapping the last tick's distance along to 600 cm past this one's: the desired speed (written only when found) and whether started. |
| `0x10BBF8` | `ai_side_event` | read | A side event within 50 cm and its sign. |
| `0x10BFA8` | `ai_plan_jump` | read | The jump plan, made the tick the jump is pressed: no grab (`+0xE0C` −1), the plan flag `+0xE10` (the event asks for a spin or a flip, its value's bits 1 and 0), the sloppy roll (`ai_sloppy`), the hold flag `+0xE20` (bit 2: let go under 1 s and choose no grab then) and the hold-to-end `+0xE1C` (bit 3, the crouch's), the first-air flag `+0xE18` cleared; then with the plan flag the spin and flip (`+0xE38`, `+0xE3C`) at 1 for those asked, and two draws, the spin's sign then the flip's (an odd draw negates; both drawn whichever axes are set). Without it the spin and flip stay as they were, and `ai_air_rotation` leaves them be. |
| `0x10C0A8` | `ai_tuck` | read | Above. |
| `0x10C140` | `ai_hurry` | read | Above. |
| `0x1125C0` | `rider_ai_path_update` | read | Above. |
| `0x112A50` | `ai_choose_path` | read | Above. |
| `0x112588` | — | read | The look-ahead: 796 cm (200 in an unused mode). |
| `0x112180` | `rider_paths_start` | read | At the start: the grid slot's position, the race line and AI path, their projections and the target. |
| `0x111D98` | `rider_machine_restore` | read | Reads a saved rider and machine back from a stream (replays): every sub-object, the state, the paths. |
| `0x26A7A8` | `path_events_in` | read | The events overlapping a range, up to a maximum. |
| `0x26A9B0` | `path_junction_in` | read | Whether a junction event (types 18 or 20) overlaps a range. |
| `0x26A0A0` | `path_read_event` | read | Reads an event (type, value, start, end), its type converted to its index in the table at `0x444FD0`: file −1, 0, 1, 10–18, 100–103, 110–113, 300 → 0–20 (so file 0 is type 1, the finish, and file 18 type 11), any other 0. |
| `0x269EA8` | `path_read` | read | Reads a path: header items, steps, events. |
| `0x26B138` | `paths_read` | read | Reads all of a block's paths. |
| `0x10B250` | `ai_air` | read | Above. |
| `0x10B0E8` | `ai_air_rotation` | read | Above. |
| `0x10CAD8` | `ai_choose_grab` | read | The grab choice (above). |
| `0x10C258`, `0x10C320`, `0x10C3B8`, `0x10CF68`, `0x10CD20`, `0x10CBE0` | `ai_may_uber`, `ai_may_tweak`, `ai_may_grab`, `ai_pick_uber`, `ai_pick_tweak`, `ai_pick_grab` | read | Above. |
| `0x10C4F8`, `0x10C758` | `ai_set_skill`, `ai_init` | read | Skill presets; `ai_init` also sets the lane class by slot and heat, the special flag (slot 1 in heat 3), the random flag (the set-up's kinds 1, 5, 6), the classes for the rival challenges, and raises the trick skill by the event (type 4: +25%). |
| `0x10DEF0`, `0x120090` | `ai_time_scale`, `rider_ease_time_scale` | read | The rubber band. |
| `0x10B590` | `ai_fall` | read | State 4: rotation by the air ahead. |
| `0x10BD10`, `0x100B90`, `0x10D1A0`, `0x10DBF0`, `0x10DA10` | `ai_rival`, `ai_strategy_revenge`, `ai_wants_reset`, `ai_attack`, `ai_block` | read | Rivals, revenge, the AI's own reset, punches and blocks: [rivals.md](rivals.md). |
| `0x10C1D0` | `ai_sloppy` | read | Sloppy when trick skill × 100 ≤ the roll. The AI's percentage rolls (this, `ai_may_uber`, `ai_may_tweak`, `ai_may_grab`, `ai_block`) are the unsigned `rand` % 100 (`divu`; the decompiler shows a signed one), the grab's index the unsigned `rand` % 15. |
| `0x10D410` | `ai_path_score` | read | An AI rider's preference for a path (*Each tick*, 2): the `+0x6C0` vtable's `+0xA4` for AI riders. |
| `0x10D870` | `ai_path_weight` | read | The lane weight by the lane class `+0xE00` and the path's lane flags. |
| `0x10C450` | `ai_path_class` | read | The lane class by grid slot and the event's kind. |
| `0x10FC30` | `riders_on_path` | read | How many AI riders (`+0x6C0` `+0x4C`) follow a path (`+0xAB8`). |
| `0x10D8F8`, `0x10DEB0` | `ai_player_row`, `ai_player` | read | The first row (`Rider+0x00`, 0x24 bytes each) both in use and marked as the player (`+0x04`); that rider (or none). |
| `0x10D938`, `0x10D990` | — | read | The rubber band's tests: the player's distance to the finish less the rider's below `+0xDC`, above `+0xE0`. |
| `0x10C9A8` | `ai_set_be_level` | read | The rider's level in the BE (interface 3, `0x148AA8`): 7, 4 or 1 by the set-up's kind (`0x144C98` 2, 1, else). |
| `0x10BC98` | `ai_event15_ahead` | read | Whether an event of type 15 lies on the AI path between the last and the current distance (up to 12 looked at). No caller found. |
| `0x108C80` | `machine_new_ai` | read | An AI (`ComputerRider`) or actor (`ComputerActorRider`, `Rider+0x878` = 1) machine, 0x1A90 bytes: the rider at `+0xF50`, the AI vtables (`+0x6E8` `0x458218`, `+0x6C0` `0x458260`), the controller `0x4581F0` (`+0xC` `ai_make_input`, `+0x14` `0x10A898`, `+0x1C` `0x10A8E8`), then `ai_reset`. |
| `0x108E88`, `0x108F88` | `ai_reset` | read | The plans and counters cleared, the jump points zero, `ai_init`, no rival (`+0xE70` −1), `+0xDF4` 1, the cruise strategy (table `0x43CB20`: 0 jump, 1 cruise, 2 chase, 3 revenge; number `+0xF38`), the grab counts cleared (`0x10D170`). |
| `0x10CAB8`, `0x10D170` | — | read | `ai_init`; the three grab-count arrays (15 words at `+0xE7C`, `+0xEB8`, `+0xEF4`) cleared. |
| `0x10A898`, `0x10A8E8` | `ai_save`, `ai_restore` | read | The machine (`rider_machine_save`/`_restore`) and 0x150 bytes from `+0xDF0`; the strategy re-pointed from its number. |
| `0x108FA8` | — | skim | The AI machine's destructor (the effects, the rider, the tumble object; 6 KB inlined). |
| `0x10B790` | `ai_gate` | read | *At the gate* above. |

## In the port

`ssx3_ride::ai::Brain` follows the AI paths and events as above, with the jump and cruise strategies, the steering, tuck and hurry. The projection is the game's cached flat one (`Line::project_flat`, horizontal lengths), and the event lookups take the last tick's distance along to the reach past this one's. The race is heat 3 (`ai::HEAT`). The paths near the probe are `paths_near`'s six (boxes holding it first, then by box distance); the race's AI riders (grid slots 1–5) take the highest preference (`ai::path_score`: lanes by the slot's class in heat 1, speed classes, the other AI riders on each path, the revenge target's path; no special paths and no noise, the port's race being heat 1 of game mode 0), the autopilot and the player's tracking (`Racer::track`, which the revenge reads) the geometric score. The rival strategies, side events, skills, grab choice, sloppy jumps and the rubber band are the game's (below and [rivals.md](rivals.md)). The race's AI riders, `ride-sim` and the game's autopilot (`--auto`, T) all use it.
