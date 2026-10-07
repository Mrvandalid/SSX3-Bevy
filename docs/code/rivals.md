# Riders against riders

Bumps between riders, punches and blocks, the knocks they give, the wobble or crash that follows, and the AI's rivals: whom it chases, when it punches or blocks, and when it resets itself. Ported in `crates/ssx3-ride/src/rivals.rs` and `ssx3_ride::ai`.

## The other riders (`Rider+0x00`, 0x24 bytes each)

Each rider keeps a row per rider index (0–5): `+0x00` the row is in use, `+0x08` the distance to that rider (cm), `+0x0C` the bearing to it (rad, atan2 in the ground plane), `+0x10` the tick of their last bump, `+0x14` the tick their contact was last tested, `+0x18` the tick of the last punch landed on it. `Rider+0x86C` is the rider's own index, `+0x878` set when it is out of the race. `+0xF0`/`+0xF8`: the revenge target, recomputed every 6 ticks (`riders_revenge`, `0x10F878`): cleared (0, −1), then set to the last other rider toward whom `ai_aggression` answers 4 (the rivalry events after a hit raise it: "the last rider who hit this one" in effect); `+0xFC` the last aggression asked. `+0xF4` the tick of its own last punch.

**The rows' upkeep** (`riders_rows_tick`, `0x10F560`, the third call of `riders_tick`, every 6 ticks): the places (`rider_places`, [race.md](race.md)); with two riders or more racing (actors left out), every rider's rubber-band distances `+0xDC`/`+0xE0` are reset to −50,000/50,000 cm, and for every pair in use the distance (in the ground plane, between the `+0x6C0` vtable's `+0x2C` positions) and the bearing are stored both ways, with `+0x1C` = an aggression of 2 or more; then `riders_revenge` when there are AI riders. Each row's bearing is to the other rider: with b the angle of pos_i − pos_j, j's row for i takes b and i's row for j takes b + π, wrapped to [−π, π) (x − 2π·floor(x/2π + ½)); the flag is i's toward j, j's row for i keeping its own. `riders_rows_reset` (`0x10F3B8`) starts them: row j in use for j ≠ the rider and set up, `+0x04` = j's player flag, the distance 10¹⁰, the rest 0; the course length `+0x4D8` = the distance to the finish now, `+0xE8` −1.

**Glances** (`rider_glances`, `0x115D48`, each step of the riding state after `rider_reaction`, and of the press and grind states): a timer (`+0x35C`) adds 1/60 while anim layer 1 is empty and is cleared while it holds anything (a glance, a reaction, a punch or block). Once it reaches 1 s, every step draws twice. First, if `rand` % 100 < 90 (unsigned, as every roll here), the first row in use flagged aggressive (`+0x1C`), not taunted for 600 ticks (`+0x20`, the game tick of the last), within 1,000 cm and more than 60° off the heading (the frame's forward `+0x1B0`) is taunted: its `+0x20` takes the tick and anim 0x13F plays past 135°, else 0x141 when the side (the angle's sign) agrees with the stance flag `+0x320`, else 0x140. Failing that (the second draw comes either way), the first row in use within 1,000 cm more than 120° off gets a head check: 0x13D on the stance's side, else 0x13C. Each plays on layer 1 (category 16 for head checks, 17 for taunts, end 0; `anim_play_id` with blend −1, the record's 0.23, and the record's fade-in 0.23 s and fade-out 0.33 s), over the bones of a mask the controller's `+0x20` holds for the start (then −1 again): the head checks `Rider+0x8D0` (neck, head, both clavicles), the taunts `+0x8C0` (lowerspine and up, both arms), until its time, summed a step at a time in the EE's arithmetic, reaches its length by an exact test (`anim_track_advance`, `0x3132D8`): 1/60 eighty times falls just short of 40/30, so a 41-frame clip holds 81 steps; the taunts have four variants each, which `anim_pick_variant` picks with a third draw (clips 6–9, 14–17 and 10–13; the head checks clips 28 and 29). So a rider with no one near draws twice a step from a second into the race, and those draws decide what the AI does next.

## Contact (`rider_contact`, `0x107888`)

After each physics step (the modes' post-steps), once per pair and tick, against every rider in the race:

- **Bumps**: the two sphere trees overlapping (`0x329A60`: a push and a contact normal n) push each rider apart by ∓0.55 of the push (its part along the ground normal taken away for a grounded rider) (`0x106538`), and, at most every 3 ticks per pair, both get a knock along n: k = (v_other · n − v_self · n) / (m_self + m_other), the rider m_other × k and the other −m_self × k. A rider's mass (`0x11FF98`): its character's weight (`0x5303B0` + character × 0x88: Moby 75, Kaori 60, Allegra 60, Mac 65, Zoe 65, Griff 85, Elise 70, Nate 84, Psymon 75, Viggo 75) × (1 + 1.5 × a stat) × (10 × boost + 1): boosting makes a rider eleven times heavier.
- **Punches**: while this rider's layer-1 anim is a punch (category 0xD) between its markers 0 and 1, at most every 3 ticks per victim, and unless the victim blocks (its layer-1 anim category 3 between markers 0 and 1): a victim 0.001–150 cm from it (`+0x110`, the root) on the punch's side (the direction to it · `+0x340` > 0) is knocked along that direction (half of it plus half the attacker's velocity direction, when moving) by (1 + 3 × a stat (`0x149038`)) × (the punch's power `+0x350` + 0.5) × 600.

## Knocks (`rider_knock`, `0x107E70`)

Not in state 10. The impulse p, held within ±555.6, goes into the velocity along the direction (in the ground plane when grounded; in the air the flight predictor restarts, `predictor_start` at `0x107FFC`, and a knock lifting the rider counts as none; ported: trace 7's player, beside another rider through a flight, has its predictor started again every fourth tick, the pair's knock cooldown). Unless tumbling (mode 2) or resetting (state 9), from |p| ≥ 40 cm/s (the unclamped size; 600 with a cheat flag): up to 600 the rider wobbles (`rider_bump`, `0x108388`), beyond it crashes (`rider_crash`) by the knock's direction against its axes as a wall hit on the snow does (forward: backing into it 0x14A/0x14B, else 0x14D–0x151 at random, `rand` % 6 above 2,222 cm/s, else % 3; side 0x148/0x149); the rivalry events record who hit whom (`0x10E228`/`0x10E3A8` for a wobble from a bump or a punch, `0x10E2E8`/`0x10E468` for a crash).

**The wobble** (`rider_bump`): only on the snow or a rail, in riding, pressing (ended), crouching or grinding: knocked from ahead (n · forward > 0.707) anim 0x37, from behind (< −0.707) 0x38, else from the side (side · n, negated with the stance flag): slower than 1,111 cm/s into it and faster than 1,388.9 cm/s overall, off a rail, the stumble 0x3C (or 0x3A) with the ground spin given a random kick (a spin under 2π: ±π × (0–2) its way, or −2…2 × π when none), else 0x3B (0x39); state 3. **State 3** (`state_wobble`, `0x12E778`): boost, the lean from the stick (reversed riding backwards; on a rail the balance; in the air none), no crouch, `+0x200` 1/15 (the anim lean's rate; its aim left as it was: ported, `AnimAim::Keep`); when the anim ends, back to the grind, the fall (4) or riding. The wobbles: clips 204–209 (16, 16, 16, 24, 16, 16 frames), category 6, blend 0.1.

## Punching and blocking (`rider_attack`, `0x1163B0`)

From the riding, crouching and falling states with `AttackLeft` (L1 or L2) and `AttackRight` (R1 or R2), on the snow (in the air the shoulder buttons grab):

- one alone, not already punching before marker 1 and not blocking between markers 0 and 1: a punch, anim 0x143 to the left (`+0x340` = the side axis) or 0x144 to the right (−side), swapped with the stance flag; the power `+0x350` starts at 0;
- held past the punch's marker 2: the wind-up 0x146/0x147 (layer 0) holds, the power rising toward 1 by 0.667/s; let go, the punch plays on (rate 1) and fades;
- both: the block 0x142 (unless punching before marker 1); held past marker 2, the held block 0x145; let go, it fades in 0.1 s.

Punches 0x143/0x144: clips 4 and 2 (22, 24 frames; markers 8/11/5 and 9/12/7), category 0xD, layer 1; wind-ups 0x146/0x147: clips 5, 3 (layer 0, looping); the block 0x142: clip 0 (13 frames, markers 4/5/4), category 3, layer 1; held 0x145: clip 1 (layer 0, looping).

## The AI

**Its rival** (`ai_rival`, `0x10BD10`, from its rows, the distance `+0x08` and bearing `+0x0C`): the current one is dropped beyond 1,050 cm or with the rider more than 600 cm off its line (`+0x4C8`); with none and the rider within 540 cm of its line, every 12th game tick, among riders within 700 cm, the one with the least distance × (1 − cos b) (b the bearing from its heading) becomes the rival, or, for the rider who last hit it (`0x10D9E8`), distance × (|cos b| + 1): a revenge. Found while cruising: a revenge switches to the fourth strategy, otherwise to chase unless the rival is the player (the vtable's `+0x44`: `Rider+0x874`, set for the human player; `+0x4C` its negation).

**Chase** (`ai_strategy_chase`, `0x100F88`): with the rival's bearing more than 90° off the line's direction (`+0x4CC`), it steers along its path, and hurries (tuck and boost) while slower than the rival, else tucks. Otherwise, within the angle atan(150 / distance) of the rival (π/2 when on it) and faster than it: if the rival is an AI rider (`+0x4C`) it changes path when they share one (`ai_choose_path`), steers along its path and tucks; else (the player) it neither steers nor tucks. Otherwise it steers along its path and tucks. A jump event switches to the jump strategy; no rival back to cruise; a revenge to the fourth. (Only a rival on its own path, `+0xAB8`, makes it choose another.)

**Revenge** (the fourth, `ai_strategy_revenge`, `0x100B90`): with the rival's bearing more than 90° off the line, it steers along its path and, beyond 200 cm with the rival slower, brakes. Otherwise it aims 300 cm ahead of the rival along the rival's direction of travel: within 15° of the line it hurries, within 50° it tucks, else it tucks if slower than the rival and brakes if faster. A jump event: the jump strategy; no rival: cruise; a plain rival (not the one who hit it) that isn't the player: chase.

**Punches** (`ai_attack`, `0x10DBF0`, every 6th game tick, in the riding state, from its rows): a rider within 200 cm at a bearing between 30° and 150° from its heading (either side), with an aggression of 3 or more toward it (`ai_aggression`, `0x155BC0`) and 2 s since its last punch: it punches toward it (right if the bearing is positive). The aggression: 3 for the event's rival character (`location_rival`, `0x145750`, by the event's peak, the word at `0x43D5A4` + event × 0x64 (the event records at `0x43D550`, 0x64 bytes: index, name, short name, course code, world, …, peak at +0x54; the courses A and B are peak 0, C and D peak 1, E peak 2): Mac on peak 0, Nate on 1, Psymon on 2, or Griff, Zoe, Elise when that is the player's character); otherwise from the career table at `0x4A726A` (by the attacker's and the other's characters and the other's profile; mostly 0 and 1 in a race). **Blocks** (`ai_block`, `0x10DA10`, every 6 ticks): the player within 200 cm punching (its layer-1 category 0xD): a block (both buttons) for 2 s, a quarter of the time.

**Its own reset** (`ai_wants_reset`, `0x10D1A0`, from the riding state's and the crash state's controls; `ResetPath`, which the state takes in the same tick): by the physics mode, a counter (`+0xE74`) counts ticks tumbling (mode 2), clears in the air (mode 1, where a flight past 30 s on the predictor's clock resets at once), and otherwise counts while 10 m or more from its path (`+0x4C8`, the distance from the rider's own path, `+0xAB8`), clearing nearer; past 222, not crashed and with no rival, it resets. A second counter (`+0xE78`) counts ticks facing more than 60° from the path's direction (`+0x4CC`) with no rival, but only resets on a rail (at once), and the flight case (the predictor's clock past 30 s) is in the air: neither branch is reached from the riding state, so in practice only the first rule acts.

## The port

`rivals::contact` runs the bumps and punches in each rider's post-step against the riders after it (each pair once a tick, as `riders_tick` orders it, [main.md](main.md)), the two sphere trees against each other as `0x329A60` does (all ten spheres, the first touching pair; one sphere, 35 cm across at 90 cm up, for a rider without a pose); `rivals::knock` the knocks, wobbles and crashes; `Board::wobble` state 3; the punch and block state with the shoulder buttons on the snow. The AI chooses its rival, chases or takes revenge, punches and blocks, from its rows and on the game tick, as the game does; the location's rival character is the only one with aggression 3 (the career table's values are left at 0). The rows and glances are `glance::update_rows` (every 6th race tick) and `glance::Glance` (each racer's state step: the draws and the anims' times; the anims aren't drawn on the pose). Departures: no rivalry events beyond the last hitter. The AI's own reset is the game's (`Brain::wants_reset`), alongside the race's own fallbacks.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x107888` | `rider_contact` | read | Above. |
| `0x107E70` | `rider_knock` | read | Above. |
| `0x108388` | `rider_bump` | read | The wobble. |
| `0x12E778` | `state_wobble` | read | State 3. |
| `0x1163B0` | `rider_attack` | read | Punches and blocks. |
| `0x11FF98` | `rider_mass` | read | Weight × stat × boost. |
| `0x14EF30` | `character_weight` | read | `0x5303B0` + character × 0x88. |
| `0x14A080`, `0x14A0E0` | `rider_character`, `rider_profile` | read | A rider's character (`0x535531` + slot × 0x1C) and profile. |
| `0x10BD10` | `ai_rival` | read | Above. |
| `0x10D9E8` | `ai_is_revenge` | read | `+0xF0` and `+0xF8` = the rider. |
| `0x100F88` | `ai_strategy_chase` | read | Above. |
| `0x100B90` | `ai_strategy_revenge` | read | Above. |
| `0x10DBF0` | `ai_attack` | read | Above. |
| `0x10DA10` | `ai_block` | read | Above. |
| `0x155BC0` | `ai_aggression` | read | Above. |
| `0x145750` | `location_rival` | read | By the peak (`0x144C78`) and the player's character (`0x147398`). |
| `0x10D1A0` | `ai_wants_reset` | read | Above. |
| `0x10F560` | `riders_rows_tick` | read | Above (*The other riders*). |
| `0x10F878` | `riders_revenge` | read | Above. |
| `0x10F3B8`, `0x10F398` | `riders_rows_reset` | read | Above. |
