# Trick events (slope style, big air, half pipe)

What differs from a race when the event is a trick event, read 2026-10-11 (PAL 1.0). The flow's states are [gameflow.md](gameflow.md)'s; the back end's tables are [backend.md](backend.md)'s; the overlays [ui.md](ui.md)'s. Ported: big air end to end (`ssx3_ride::event`, `ssx3-game --event ABA1`); slope style and half pipe still race ([deviations](../deviations.md), *The back end, open points*).

## The set-up (handler 0, `gmhandler_trick_setup`, `0x238CF8`)

`gamemode_select` gives types 1–3 handler 0 (vtable `0x47C9F0`; Multiplayer handler 9). Its set-up runs from `gamemode_init_handler` each time the event is set up (the first set-up, the retry's state 13 and the restart in place). The `GameModeMan` (gp−0x4A0) fields by their use here: `+0x00` the heat, `+0x10` the slots with a score after the player, `+0x14` how many of them only have a drawn score (state 1's enter puts `+0x10` − `+0x14` AI riders **on the course**), `+0x18`/`+0x40` each slot's character and override, `+0x6C` (−1), `+0x70`/`+0x74` the next and last heat, `+0x78` **the run's time limit in ticks**, `+0x7C`/`+0x8C` a goal and its flag (cleared), `+0x84` a new event, `+0x88` **the limit's timer running**, `+0x90`, `+0x94`, `+0x98` heats continuing, `+0x9C` the event done. The handler's own `+0x04`: three rows of ten scores, one per heat.

1. `+0x8C` and `+0x7C` cleared.
2. Outside World Circuit: `+0x10` = 5; `+0x14` = 4 for slope style, else 5 (**one AI rider rides a slope style; big air and half pipe are the player alone**); `+0x6C` = −1, `+0x90` = 0, `+0x94` = 1 for slope style; the rows cleared and the results cleared (`+0x24`, `0x238C08`); with `+0x84` the riders seated (`gmhandler_trick_seat`); `+0x74` = `+0x70` = 3; the AI's scores drawn (`gmhandler_trick_ai_scores`). So Quick Play is the final heat alone.
3. Always: `+0x78` = `newrace_event_time(heat)` × 60 (the record's limit, [backend.md](backend.md): 60 s for Crow's Nest); `+0x94` = 0 for half pipe, else 1 (its reader not followed).
4. The heat = `+0x70`, then by it: **2** (World Circuit's second run): `+0x9C`, `+0x98` cleared, `+0x74` = `+0x70` = 1, the results the first two rows' sums (slot 0 zero) and ranked. **0 or 1**: `+0x14` = `+0x10` = 5, the heat, `+0x70`, `+0x74` 1, `+0x88` = 1, `+0x90`, `+0x98`, `+0x9C`, `+0x80` cleared, slot 0 of each row 0; with `+0x84` the rows and results cleared, the seating and the scores drawn; the results row 3 ranked (the two leaders' characters written to the riders' manager's `+0x20`/`+0x24`, not followed), then row 1 ranked; `+0x84` cleared. **3**: `+0x74` = 3, `+0x88` = 1, `+0x98` = 1, `+0x70` = 3, `+0x9C` and `+0x84` cleared, the results row 3 (slot 0 zero) ranked.

**The seating** (`gmhandler_trick_seat`, `0x239810`): the player's character (`newplayer_character` of the first used slot) and the location's rival (`location_rival`); the characters 0–9 but those two, shuffled by `race_rng_shuffle`; slot 0 the player (override `0x147410`), slot 1 the rival, slots 2… the list (at most eight), no overrides; outside World Circuit slot 1 is the list's last instead.

**The drawn scores** (`gmhandler_trick_ai_scores`, `0x239978`): for the slots on the course (`+0x10` − `+0x14` + 1: the player and its AI riders) the places 5, 4, … and every row zeroed; for drawn rider k (slot on + k) each heat's score `newrace_ai_score(heat, k, newplayer_difficulty(0))` (outside World Circuit heat 1's, copied to rows 2 and 3), its place k, the result row 1's; then all ranked. Draws come from the race's generator (seeded once a load, [gameflow.md](gameflow.md)); `newrace_ai_score`'s draw is `divu` (unsigned) mod 200, and its factors are gp words 0.9 (`0x49BC58`), 0.0005 (`0x49BC5C`), 1.2 (`0x49BC60`).

**`race_rng_shuffle`** (`0x23C648`) makes **25** swaps (the counter starts at 24 and the body runs while it is ≥ 0 after its decrement; the earlier note's 24 was one short).

**Ranking** (`results_rank_scores`, `0x238A48`): the order (`0x536108`) and places (`0x536130`) reset to 0–9, the order sorted with `qsort` (`0x418AE8`) by `0x245B40` (the results compared **unsigned**, highest first; `0x245B88` is the race's ascending twin), the places then sorted by `0x245BD0` (ascending by the order's entry, giving its inverse).

## The run

- **Riders**: state 1 writes the AI count `+0x10` − `+0x14` into the race setup (0 for big air). The start is the race's: state 10, 1 (the intro), 2 (the screen, overlay 9), 3 (the countdown runs for every kind but 4–6), 4.
- **The time limit** (`rider_time_limit`, `0x125228`, [rider.md](rider.md)): called in `rider_step_touch_and_tick` after `rider_track_update` and the AI path's update, before `trick_tick`; for a human player not finished, outside free ride, with `+0x88` set and race rule 9 (No Checkpoints) clear: once the race's elapsed ticks pass ⌊`+0x78` × 1/60⌋ (unsigned, gp−0x787C) × 60, DNF (`Rider+0x480`), `rider_finish`, `arcade_level_line(2)`.
- **The clock** (`hud_update`, [ui.md](ui.md)): with the limit it shows the ticks left, seconds rounded up (no hundredths); 10 s or less blinks (`+0x3D0` += 1/60, `0x49D33C`, wrapping; 0.5 at zero).
- **The warning** (`time_warning_tick`): the same limit ([time-warning-audit.md](time-warning-audit.md)).
- **The HUD flags** by type (`0x477CB8`): slope style `0x1530C056` (positions, score, clock, records, progress bar), big air and half pipe `0x1530C016` (score, clock, records board). The records board (flag 0x10: the player's `trick+0x198` against the three best results, by `0x536108`) is computed in `hud_update` and not drawn by the port.

## The results (`score_results`, `0x239108`, handler `+0x44`)

At each rider's finish (`rider_result_submit`): its score (`trick+0x198`, banked as it crosses; the open sequence isn't) into the heat's row at its slot, or 0 and the DNF mark (`0x5360A8`) when `Rider+0x480`. Then, only once `race_over`: **heat 2**: the results the two rows' sums, ranked, then row 2; through (`+0x70` = 3, `Rider+0x100` = 1, World Circuit difficulty up for first) in the first three, else `+0x70` = 1 (`+0x100` 0, difficulty down). **Heat 1**: `+0x74` = `+0x70`; the sums ranked; `+0x70` = 3 in the first three, else heat + 1; the results row 1, through when either ranking put the rider in the first three. **Heat 3**: `+0x9C` = 1; every rider still riding (`+0x470` < 0) projected (`rider_projected_score`, `0x122E50`, not ported: no rider rides on in big air); row 3 ranked; `+0x74` = `+0x70`; outside World Circuit or past third `+0x70` = 3, else both 0; the first three through (World Circuit difficulty up), else not (down). Last, the reward value for the player's place (gp−0x5164 first, gp−0x5160 second, else 0) to its rider's `+0x2F8`.

`gmhandler_run_score` (`0x238468` → the handler's `+0x4C`, `0x239BB8`): a slot's score in run r (0–2), 0 while the heat is below r.

## The screens

**Before the event** (`ov_open_event_screen(2)`, `0x20A940`): free ride none; a race (type 0) 8; Multiplayer's others 0x15; types 4–11 0x14; else **9**. A replay playing back: 17.

**Overlay 9** (`41freestyle_pre`, vtable `0x4723A8`; `ov_pretrick_setup` `0x1FBD68`, start `ov_pretrick_start` `0x1FC7B0`, update `ov_update`, events `0x20D360`, answers `0x20D350` as overlay 8's): the screen and `OV_darkblue` from thread 0, `ov_one_option`; `track_event` "%s - %s" of the event's name and the kind's word (1 `kT_cmnSlopeCaps`, 2 `kT_cmnBigAirCaps`, 3 `kT_cmnPipeCaps`). `objText1`/`objText2`: World Circuit heat 1 `kT_FSOBJ2HeatsQF`/`kT_FSOBJHeatsGrandTtl`; heat 2 `kT_FSOBJEarnXpts` of (third place's two runs − the player's first; `kT_CMNHELPEarnedEnoughPoints` at 0 or less), `objText2` not drawn, `bullet1` hidden; heat 3 `kT_FSOBJFinalSolo`/`kT_OVRCMNPlaceTop3Medal`. Outside World Circuit `kT_OVRCMNPlaceTop3Medal` and (not in Multiplayer, where `objText2` isn't drawn) `kT_OVRCMNCollPointAndMulti` for slope style, else `kT_OVRCMNCollPointIcons`. `heat1_tab`, `heat2_tab`, `finalheat_tab` hidden; World Circuit shows the heat's (0–1, 2, 3) and hides `title`; else `title` `kT_CMNStateMultiPlay` or `kT_CMNStateQuickPlay`. `heat1`: World Circuit below heat 3 `kT_OVRCMNHeat1`, else `kT_OVRCMNScoreColon`; `column_secondrun`, `column_total` hidden outside World Circuit and in heats 1 and 3. Lines 1–3: the order's next slot (the player's passed over once), `rider_%d` its character's name, `run_1.%d` its run (row 3 in the final, else row 1), `run_2.%d` and `total_%d` its second run and sum in World Circuit's heat 2, else "- - -". `p0rider` the player's name, `p0run1` its first run in heat 2, else "- - -"; outside Multiplayer `p1rider` not drawn and `p1dashes` hidden; `topScore` the event's record (`score_record_value`). Start: `p0rider` and `p0run1` (`p0run2` in heat 2) pulse, in Multiplayer `p1rider`, `p1dashes`; `fe_sound(14)`, `0x2A2EE8`.

**The finish** (`ov_open_finish`, `0x20CCA8`: kind 0 or Multiplayer 12; kinds 1–3 and 6 **13**; free ride none): overlay 13 (`finishov`, vtable `0x473968`; `ov_trickfinish_setup` `0x1E8248`; `ov_trickfinish_update` `0x1E8800` as 12's, events `0x1E88C8`, answers `0x1E8918`, message `0x1E8938`). As 12, but: `firstrun`–`finalrun` hidden, then (not in kind 6) the heat's shown (0–1 `firstrun`, 2 `secondrun`, 3 `finalrun`); platinum in heat 3 or types 4, 5, gold/silver/bronze in heat 3 or type 5; `place%d` drawn only for the player's place + 1, `place6` shown past sixth; `pointstotal` `kT_OVRCMNPointstotal` of the player's result (`0x536040`); `screendata` and `3D Ov` hidden in Multiplayer, when the player is out, for types 9–11, and in heat 1 with `+0x70` = 3.

**The results**: `ov_results_screen` gives the final standings (11) in heat 3 (and types 0, 4, 5), else the freestyle standings (10, `42freestyle_standings`, not read). The final standings already show scores for kinds other than 0 and 5 ([ui.md](ui.md)).

## What's left for the other types

- **Slope style**: an AI rider on the course (slot 1: the rival in World Circuit, else the shuffle's last), whose run is scored by `score_results` like the player's, and `rider_projected_score` (`0x122E50`) for it when the player ends the race; the HUD's positions and progress bar (`0x1530C056`); `+0x94` = 1. The AI's trick choices in a trick event are not read.
- **Half pipe**: as big air (alone, `0x1530C016`), 120 s; `+0x94` = 0, whose reader isn't found yet.
- **World Circuit**: the three heats (`+0x70`), the freestyle standings (10), the difficulty drift, medals and rewards.
- Other readers of the kind (`0x535610`) and type (`0x535612`) not followed for trick events: the music's category (`music_pick_race_song`), the DJ and speech, `arcade_level_line`, the finish cue (`audio_rider_finish`: cue 0x24 for kinds 2, 3), the HUD's finish display for a trick event.

## Functions

| Address | Name | Status | |
|---|---|---|---|
| `0x238CF8` | `gmhandler_trick_setup` | read, ported | Above (`TrickEvent::setup`). |
| `0x239810` | `gmhandler_trick_seat` | read, ported | Above. |
| `0x239978` | `gmhandler_trick_ai_scores` | read, ported | Above. |
| `0x238A48` | `results_rank_scores` | read, ported | Above (`event::rank`; ties keep slot order, `qsort`'s order not read). |
| `0x239108` | `score_results` | read, ported | Above (`TrickEvent::result`; World Circuit's difficulty drift not). |
| `0x238468`, `0x239BB8` | `gmhandler_run_score`, — | read | A run's score. |
| `0x1453D0` | `newrace_ai_score` | read, ported | `event::ai_score`. |
| `0x1454F8` | `newrace_event_time` | read, ported | `event::event_time` (the gp−0x1F34 fallback not). |
| `0x23C648` | `race_rng_shuffle` | read, ported | `event::shuffle`, 25 swaps. |
| `0x125228` | `rider_time_limit` | read, ported | `Race::step` (`Race::time_limit`). |
| `0x20A940` | `ov_open_event_screen` | read, ported | `flow::event_screen`, `Flow::open_results`. |
| `0x1FBD68`, `0x1FC7B0` | `ov_pretrick_setup`, `ov_pretrick_start` | read, ported | Overlay 9. |
| `0x1E8248`, `0x1E8800` | `ov_trickfinish_setup`, `ov_trickfinish_update` | read, ported | Overlay 13. |
