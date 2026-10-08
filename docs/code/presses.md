# Board presses

Nose and tail presses, their pivots (butters) and the press state (1), on the snow and on rails. Ported in `crates/ssx3-ride/src/press.rs`.

## Starting one (`rider_board_press`, `0x1161D0`)

Each tick in the riding state (`state_ride_input`, with `BoardPress`, the right stick's vertical, word 1 bits 6–11) and the grind state, after the jump (`rider_rail_jump`) has had its chance to hand over to the crouch (so the crouch state never presses), and ending the riding state's step before its aims: a non-zero value, in grind stance 1 or 2 (not across a rail), and on the snow only while moving forward (velocity · the forward in the ground plane `+0x3A0` ≥ 0), presses: positive the nose (anim 0x18, `Rider+0x330` = 1), negative the tail (0x20, 2); state 1. While `+0x330` is set the rail reach's capsule is shorter (L = 170c + 50(1 − c)), a rail caught keeps grind stance 1 or 2 by the stance flag, and a touchdown skips the pitch check and lands into the press (anim 0x1A/0x22, state 1).

## The press state (`state_press`, `0x12FC80`)

Its object: `+0x00` the phase, `+0x04` seconds pressing, `+0x08` seconds fully pressed, `+0x0C` seconds the stick has been let go, `+0x10` the jump held, `+0x14` the rider; entered (`0x12FC60`) all zero, `Rider+0x360` = 0. The pad word in state 1: bits 13/14 boost, 15 `JumpHeld` and 16 `JumpPressed` (`rider_rail_jump`), 17 `OllieHeld` (R3 in `INPUT.MAP`: the ollie out), 18–23 `CruiseTurn`, 24–29 `RailBalance`, word 1 bits 0–5 `BoardPress`, 6–11 `BoardPivot`. Each tick: the finish state when `+0x470` ≥ 0 (`0x116378`); `ResetPath`; a rail catch; leaving the snow (`press_air`, `0x12FFF8`); the jump (Cross pressed, on the snow or a rail) ends the press into the crouch (`rider_rail_jump`: `press_end_pivot`, then state 2); boost; no crouch; on the snow the lean aims at the stick held within ±|0.5 − |p|| (p = the pivot `+0x280`), on a rail the balance at the stick within ±0.5; the layer-1 glances. Then by phase:

- **0, pressing in** (`0x130228`): while `BoardPress` ≠ 0 or |`BoardPivot`| ≥ 0.5, the press depth `+0x268` aims at 1 at 2/s and the hold `+0x274` at 0.5 at 1/s; at depth 1 the press scores (`trick_press_start`, `0x1199F8`: `trick+0x28` and `+0x10` the kind, the press time `+0x2C` from 0), phase 1, the hold anim 0x1C (nose) or 0x24 (tail) with p = 0 (nose) or 1 (tail). Let go: the depth aims at 0 at 2/s, phase 3, the release anim 0x19 or 0x21.
- **1, holding** (`0x1303E0`), in order, each ending the tick if it acts:
  1. `0x1306B0`: during the switch anims 0x17/0x1F nothing else; not pivoting, on the snow, without a ground spin, riding backwards switches the stance (`rider_switch_if_backwards`) and the press changes ends: anim 0x17 (nose to tail) or 0x1F.
  2. `0x1307B8`, the ollie out: `OllieHeld` seen held sets `+0x10`; set, and `OllieHeld` let go: the pivot ends (`0x131428`), anim 0x23 (|p| > 0.5) or 0x1B, off any rail's stance, `rider_ollie(1)` (a full crouch's kick), the air (physics mode 1, state 5).
  3. `press_pivot` (`0x1308D8`), with the right stick's size m = max(|press|, |pivot|): at 0.1 or more, moving forward and `+0x10` clear: its angle θ = atan2(pivot (negated with the stance flag), press); a = pπ; the gap d = θ − a wrapped to ±π. Pivoting already (anims 0x1D, 0x1E, 0x25, 0x26) or within 27°: a turns toward θ at 2 d/s, p = a/π wrapped to ±1. Otherwise a pivot starts: from the tail end (|p| > 0.5) p = −0.85 for d > 0 else 0.85, from the nose −0.15 for d < 0 else 0.15. Then within 0.15 ≤ |p| ≤ 0.85 the hold aims at 0.5 at 1/s and the pivot anim plays: a nose press 0x1D (p > 0) or 0x1E, a tail press 0x25 or 0x26; starting it (not pivoting before) flips the stance (`press_flip`, `0x12FEC8`: the stance flag and the mirror toggled, the model's root at 0° or 180°, grind stance 1 ↔ 2, p negated). With the stick under 0.1 (or backwards, or `+0x10` set): p settles toward −1, 0 or 1 by its region at 1.5/s (`0x1313A8`); while 0.2 < |p| < 0.8 that's all; the stick let go counts as released (`+0x0C` = 1); the pivot ends (`press_pivot_end`, `0x131428`): from a nose pivot at |p| ≥ 0.5, or a tail pivot at |p| ≤ 0.5, it scores (`trick_press_pivot`, `0x119AD8`: the kind, and π more spin, `trick_set_spin`) and the press is now the other end (0x24 with `+0x330` = 2, or 0x1C with 1); otherwise it flips back and holds as before.
  4. `press_depth` (`0x130DD0`): the hold aims at the press stick (negated for the tail, at least 0): for the first second at most 0.5 + t/2, after it 1 if the stick (or the pivot) passes 0.5, else 0; at a rate from two curves by the hold, blended by min(t × 0.2, 1) (`gp−0x1FDC`: 0 → 0.2, 0.4 → 0.4, 0.6 → 0.4, 1 → 0.2; `gp−0x1FD4`: 0 → 0.3, 0.4 → 1.2, 0.6 → 1.2, 1 → 0.3; per second), or at 1/s when it crosses 0.5. **Fully pressed (the hold at 1) for more than a second, the rider crashes**: anim 0x167 (tail) or 0x166 (nose).
  5. `press_release` (`0x131200`): the press stick and pivot both at rest for over half a second, or pushed past 0.8 the other way: the hold aims at 0 at 2/s; once under 0.5 the press lets go: the depth aims at 0, phase 3, anim 0x21/0x19. A hold of exactly 0 lets go whatever the stick (a press stick short of half way after the first second aims it there).
- **2**: back to 1.
- **3, letting go** (`0x1304E0`): once the release anim is gone or the depth is 0: the press piece ends (`0x119A38`: the sequence ends and starts again, keeping the air time, the rail's kind and its distance (the rail kind also the next jump's "Rail To")), back to the grind (on a rail, `state_grind_enter`) or riding (state 0). Pressed again meanwhile, the same way past half way (below −0.5 during 0x21, above 0.5 during 0x19), it presses in again (0x20 or 0x18, phase 0).

**Leaving the snow** (`press_air`): the ground post-step has already run `rider_ollie(−1)`, whose `trick_takeoff_end` ends and pays the sequence with the press in it (its kind `trick+0x28` naming it) and makes the kind the next jump's "Nose/Tail Press To" (`trick+0x10`); as does the ollie out (`press_ollie` → `rider_ollie(1)`). Then off any rail's stance; not pivoting, the press-to-air anim 0x1B/0x23 and the air state; pivoting, phase 2, still the press state in the air, where p settles at 1.5/s (to 0 in a tail pivot 0x25/0x26, to ±1 in a nose pivot 0x1D/0x1E), and once settled (|p| ≤ 0.15, or ≥ 0.85) the pivot scores (`trick_press_pivot`, π of spin in the new sequence), that sequence ends and is paid (`0x119A38`), the air idle and the air state.

**The anims** (category 4; blend 0.23): in 0x18/0x20 and out 0x19/0x21 (update kind 14: the clip scrubbed by the depth, out by 1 − depth; clips 327, 336, 333, 342); the holds 0x1C/0x24 (kind 15: three clips by clamp(2 × hold − 1, ±1): 0x1C (329, 328, 330), 0x24 (339, 337, 338)); the pivots 0x1D/0x1E (kind 13: scrubbed by |p|; clips 334, 335) and 0x25/0x26 (by 1 − |p|; 343, 344); the switches 0x17/0x1F (kind 0; 325, 326; end behaviour 9: back to the hold by `+0x330`); out to the air 0x1B/0x23 (kind 0, category 9; 332, 341; end behaviour 1: the air idle); landing into one 0x1A/0x22 (category 10; 331, 340).

## Scoring and names

The press time `trick+0x2C` scores 100 points a second (`trick_tick`) with its milestones (5 s 1,000, 10 s 2,000, then 4,000 every 5 s to 120 s); each pivot π of spin (500 points). The piece's descriptor (`trick_descriptor`, the press branch, `trick+0x28` set) by the half turns h of its spin total and the press time t: h < 2 and not (h = 1 with t ≥ 3): "Nose Press"/"Tail Press", on a rail "Nose Slide"/"Tail Slide", h in the rail spin's word ("180"); h = 1 with t ≥ 3: the butters by time (under 6 s "Nose/Tail Butter", 6–9 "… Butter the Muffin", 9–12 "… Butter Pressident", from 12 "… Butter Buddha"); h from 2: "Butter", from 6 "Like Butter", from 12 "Sweet Butter" (words at `0x43CEE0`, descriptor word 1 bits 20–23). After a press the next jump's name starts "Nose Press To"/"Tail Press To" (`trick+0x10`), and a jump landing into one ends "To Nose Press"/"To Tail Press".

## The AI

`ai_strategy_cruise`'s side events (`ai_side_event`, `0x10BBF8`) press: `BoardPress` against the event's side for 60 ticks, then with it; in state 1 (`ai_press`, `0x10AD78`) it steers, presses by the side event and balances by twice its side axis's z. Ported (`ai::Brain`: the side event's counter and the press stick in the cruise, `ai_press` in state 1); the AI riders press on the courses with side events (locations 6, 11, 30, 35, 42, 48; Snow Jam has none).

## The port

`ssx3_ride::press` runs the press state: starting, the depth and hold, the pivot and its flips, the switch when riding backwards, letting go and pressing the other end, the over-press crash; the board holds the lean (or balance) in, drops the crouch and brake, kicks a full crouch's ollie out, and shortens the rail reach. `Tricks` scores the press piece (100 a second, milestones, π a pivot) and names it; the next jump's name starts "Nose/Tail Press To". Leaving the snow, the takeoff pays the piece (`press_end` at the launch or jump), and a pivot under way settles in the air in phase 2 with no air tricks (`Press::air_step`), then scores in a piece of its own, the jump losing its "Press To" and "Switch", and the air state starts with its idle. It steps in the state step, before the board's (`Tricks::state_input`): the start ends the riding state's step before its aims (`Board::press_entered`), Cross ends the press into the crouch, and `OllieHeld` let go asks the board for the ollie out (`Board::ollie_out`); the piece's time, and its end at a bump, crash or takeoff, come after the step. The right stick presses (the keyboard's I, K, J, L), R3 (O) ollies out. What differs from the game is listed in [deviations.md](../deviations.md) (*Presses*).

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x1161D0` | `rider_board_press` | read | Above. |
| `0x12FC60` | — | read | State 1's entry. |
| `0x12FC80` | `state_press` | read | State 1. |
| `0x130228` | `press_in` | read | Phase 0. |
| `0x1303E0` | `press_hold` | read | Phase 1. |
| `0x1304D0` | — | read | Phase 2: to 1. |
| `0x1304E0` | `press_out` | read | Phase 3. |
| `0x1306B0` | `press_switch` | read | Riding backwards in a press. |
| `0x1307B8` | `press_ollie` | read | The ollie out. |
| `0x1308D8` | `press_pivot` | read | The pivot. |
| `0x130DD0` | `press_depth` | read | The hold and the over-press crash. |
| `0x131200` | `press_release` | read | Letting go. |
| `0x12FFF8` | `press_air` | read | Off the snow during a press. |
| `0x12FEC8` | `press_flip` | read | A pivot past half: the stance flips. |
| `0x1313A8` | `press_settle` | read | The pivot settles to −1, 0 or 1. |
| `0x131428` | `press_pivot_end` | read | A pivot ends: from a tail pivot (0x25/0x26) at \|p\| ≤ 0.5, or a nose pivot (0x1D/0x1E) at \|p\| ≥ 0.5, `trick_press_pivot` with the side as it was and the meter added, the hold anim of the other end (0x1C with side 1, or 0x24 with 2); otherwise `press_flip` and the hold anim it came from. |
| `0x116378` | `rider_finished` | read | `+0x470` ≥ 0: state 10. |
| `0x1199F8` | `trick_press_start` | read | `trick+0x28`, `+0x10`, the press time. |
| `0x119AD8` | `trick_press_pivot` | read | `(trick, side)`: `trick+0x28` the side pressed before the pivot (so the piece keeps the end it started from), π more spin (`trick_set_spin`, whose return the caller adds to the meter at once: 0.0, so the pivot's share waits in the accumulator for the piece's end, as the port's does). |
| `0x1047F0`, `0x104728`, `0x1046B0` | — | read | Update kinds 13, 14, 15 (above). |
| `0x10AD78` | `ai_press` | read | The AI in state 1. |
| `0x100680` | `ai_strategy_cruise` | read | Its side events press (above). |
| `0x12FE98` | — | read | State 1's leave: the press side `+0x330` 0, `+0x274` (update kind 15's value) aims at 0 at 1/60 a tick, `+0x268` at 0 at 1/30. |
| `0x131348` | `press_end_pivot` | read | From `rider_bump` and `rider_rail_jump`: the pivot settles and ends (`press_settle`, `press_pivot_end`); pressing (side 1 or 2), the piece's restart meter (`0x119A38`) is added. |
