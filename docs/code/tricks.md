# Tricks and the meter

How the game scores tricks and fills the adrenaline meter, read from the code and its control map. The port's transcription is `ssx3_ride::trick`.

## Controls

`DATA/CONFIG/INPUT.MAP` (and `INPUT2.MAP`, the second control configuration) define every control as an expression over the pad, which the game evaluates (`0x320710` → `0x320BD0`, a small expression interpreter). The riding ones (configuration 1):

| Action | Expression |
|---|---|
| `CruiseTurn` | max(D-pad right, stick right) − max(D-pad left, stick left) |
| `CruiseCrouch` | max(D-pad up, stick up): the tuck (`Rider+0x220`) |
| `CruiseBrake` | max(D-pad down, stick down): the brake (`Rider+0x214`) |
| `PrewindSpin`, `PrewindFlip`, `Spin`, `Flip`, `RailSpin` | the D-pad (configuration 2: the stick) |
| `RailBalance`, `HandplantBalance`, `AirAdjRotLR`, `AirAdjRotFB` | the stick |
| `BoardPress`, `BoardPivot` | the right stick |
| `AttackLeft`, `AttackRight` | max(L1, L2), max(R1, R2): punches |
| `JumpPressed`, `JumpHeld` | Cross |
| `BoostPressed`, `BoostHeld`, `Tweak` | Square |
| `Handplant` | Circle (configuration 2: Triangle; Circle looks back) |
| `Trick1`…`Trick15` | the grabs: L1, L2, R1, R2, L1+L2, L1+R1, L1+R2, L2+R1, L2+R2, R1+R2, L1+L2+R1, L1+L2+R2, L1+R1+R2, L2+R1+R2, all four, each exactly that combination held |

The game names the actions in this order (`input_map_names`, `0x226BA8`), and the code refers to them by index: 0 `CruiseTurn`, 1 `CruiseCrouch`, 2 `CruiseBrake`, 3 `BoardPress`, 4 `BoardPivot`, 5–6 `AttackLeft`/`Right`, 7 `PrewindTurn`, 8 `PrewindSpin`, 9 `PrewindFlip`, 10 `AirAdjRotFB`, 11 `AirAdjRotLR`, 12 `LateSpin`, 13 `RailSpin`, 14 `Spin`, 15 `Flip`, 16 `WipeoutRecover`, 17 `JumpPressed`, 18 `JumpHeld`, 19 `BoostPressed`, 20 `BoostHeld`, 21 `Tweak`, 22 `OllieHeld`, 23 `RailBalance`, 24 `HandplantBalance`, 25 `Handplant`, 26 `GateAnticipate`, 27–30 `UberGrind1`–`4`, 31–45 `Trick1`–`15`, 46 `ResetPath`, then the camera, menu and editor actions.

The player's pad words are packed from these by `0x127998` (`player_make_input`), by the rider's state, as bits and 6-bit signed fields (value × 31). Riding: bit 12 `ResetPath`, 13 `Handplant`, 14 `JumpPressed`, 15 `JumpHeld`, 16 `BoostPressed`, 17 `BoostHeld`, 18–19 the attacks, bits 20–25 `CruiseTurn`, 26–31 `CruiseCrouch`, word 1 bits 0–5 `CruiseBrake`, 6–11 `BoardPress`. Crouching: 13 `JumpHeld`, 14 `BoostHeld`, bits 15–20 `PrewindSpin`, 21–26 `PrewindFlip`, word 1 `PrewindTurn` and `RailBalance`. In the air: 13 `Handplant`, 14 `Tweak`, 15 `LateSpin`, byte 2 the grab index (0–14, the first `TrickN` true, or −1; `0x1276F0`), bits 24–29 `Spin`, word 1 bits 0–5 `Flip`, 6–11 `AirAdjRotFB`, 12–17 `AirAdjRotLR`, 18–19 `BoardPress` as −1, 0 or 1 (beyond ±0.5). `LateSpin` is 0 in both maps.

## Spins and flips

The air state (`state_air_input`, `0x133308`, its object at `machine+0x230`) turns the rider by half turns of spin and whole turns of flip. Its fields: `+0x00` a sub-state (below), `+0x0C` the phase, `+0x14`/`+0x10` the spin and flip targets, `+0x1C`/`+0x18` how far each has turned, `+0x20`/`+0x24` turned this jump, `+0x28`/`+0x2C` the stick's adjustment, `+0x30`/`+0x34` the rotation's total (scored), `+0x38`/`+0x3C` the speeds, `+0x44` a flag, `+0x48`/`+0x4C` how long each direction has been held, `+0x54` how long since the D-pad was let go, `+0x58` the rider. The rates it turns at go to `Rider+0x2DC` (spin) and `+0x2E0` (flip). Per 60 Hz tick:

1. **Starting** (phase 3, idle, no grab anim playing, the D-pad pressed): the direction is snapped to the nearest of eight (`snap_to_eight`, `0x1158B8`), then `air_rotation_start` (`0x135B30`) sets the targets to ±π and ±2π by the signs (0 for an axis not pressed) and folds the adjustment into the angles; the totals are cleared, the speeds set to 4.49966 (spin) and 2.99977 rad/s (flip), and a new trick piece begins (`trick_air_start`). Phase 0.
2. **Phase 0**: with no targets, it waits for the angles to come back to 0 (then phase 3). Within 5° of the start (|angle − target| ≥ step − 5° on either axis) a let-go D-pad clears the targets: a tap turns back. Past 5°, phase 1.
3. **Phase 1**, D-pad held: each axis's hold time counts; within 45° of its target, a held direction extends it by another step (another half turn, another flip), and an axis with no target gets one in the held direction after 0.2 s held (a spin added to a flip). A target beyond 2π slows that axis: × 0.799952 for the spin, × 0.639923 for the flip, down to 2.99956 rad/s. D-pad let go: the let-go time counts; a target more than a step away is pulled back a step; after 0.3 s that becomes the target and the rotation counts as done within 45° (before then, only on reaching it exactly): phase 2.
4. **Phase 2**: on reaching the targets, the angles and targets are cleared, phase 3. Otherwise (not grabbing) it checks for a turn at a wall (`air_wall_turn`, `0x135BE0`, which can turn the rider round with anim 0x120).
5. **The rates**, by axis: 0 at the target; pressing against the rotation, min(speed, 2.00013 / (1 + 0.349496·stat)); let go, at least 5x + 7.5(1 − x) rad/s (x = the remaining angle / 2π; only with the other axis let go too), eased by (0.8y + 0.2) within the last 45° (y = remaining / 45°); otherwise the speed. Then × (1 + 0.500259·stat), and × 2 while `Rider+0x2EC` runs (a timer counted down in `rider_meter_tick`; not seen set in a race).
6. **The adjustment** (the stick, beyond 0.2; none while grabbing): each axis moves toward ±100° (a forward flip only to 45°; ±20° with `BoardPress` held) by (|stick|/2 + 1/2) × clamp(10 × distance / 100°, 0.1, 1) × 0.05 rad a tick, and stays where it is when let go. Its change carries the angle with it toward the target. Then the angle moves toward the target by rate / 60. The drawn rotation is turned + adjustment (`air_apply_rotation`, `0x134DD0`: about the up axis by −(spin), about a side axis by the flip, round a bone of the body).
7. The totals go to `trick_set_spin` (negated for the other stance) and `trick_set_flip`. The adjustment / 100° is aimed into `Rider+0x298` and `+0x28C` at 1/6 a tick, for the anims.

**The sub-state** `+0x00`: 1 after a prewound takeoff, when the stick turns the rotation as the D-pad does (and adjusts nothing) until the D-pad is pressed, or the stick is let go with the let-go time past 0.3 s; 2 while `LateSpin` is held with the stick; 3 while a grab anim plays.

**The prewind** (`state_crouch_input`, `0x12E9B8`): while crouching, `Rider+0x2A4` (spin) and `+0x2B0` (flip) each aim at −1, 0 or 1 by the D-pad (beyond ±0.2), at a rate of 5 × the gap / 60 a tick (a twelfth of the gap). At the jump they are snapped to eight directions with a 0.2 dead zone. **At the takeoff** (`state_air_enter`, `0x133128`): with no prewind, phase 3 and nothing turns. Otherwise phase 0, sub-state 1, the speeds 4.49966, or for an axis prewound max(4.49966, 7.00038 × the larger prewind) (the flip × 2/3), and the rotation starts in the prewind's directions. The prewound rotation still needs the direction held on the first ticks (step 2).

**The air state's exit** (`state_air_exit`, `0x134CB0`): it fades layer 1 out, clears the prewind and the adjustment targets, **applies the drawn rotation to the rider's root** (so a 180 lands facing backwards and a part turn lands sideways), and leaves a spin on the ground: the spin rate × 0.75 rounded to π/2, 3π/2 or 5π/2 rad/s (signed by the remaining direction), the flip rate 0.

**Riding switch** (`rider_switch_if_backwards`, `0x114CC0`, from the touchdown and the riding, crouching and state-10 inputs): with no brake and the velocity · the board's forward ≤ −111.1 cm/s, the root turns 180° about the up and `rider_switch_stance` (`0x115168`) toggles `Rider+0x320` (`+0x324` is the rider's own stance, set at setup from the character's profile record: the 0x88-byte records whose flag sits at `0x5303B4` + character × 0x88; Moby, Allegra (Arielle), Elise and Psymon ride goofy, Kaori, Mac, Zoe, Griff, Nate and Viggo regular; `+0x320` starts equal to it), turns the model's root round and copies the flag to the controller's mirror flag (`+0x18`, which new anim instances take: the clips play mirrored, `docs/formats/rider.md` §6), and negates the frame's forward and side and the lean, brake and pitch values. Switch without boost, the friction is × 1.115 and the speed cap × 0.98 ([physics.md](physics.md)).

## The air state's anims

Anims on layer 2 hold their last frame when they end (update kind 0 only marks the instance's `+0xC0`; an instance goes when a fade-out ends, `anim_fade_step`), so each anim below stays until another replaces it. A new anim takes the record's default blend (0.1 s for the takeoffs and spin starts, 0.23 s for the rest) and the playback rate the controller holds at `+0x1C` at the time (set just before, then put back to 1).

- **The crouch** (`rider_anim_by_prewind`, `0x12EE30`, with the table at `0x43D388`, each crouching tick): with no prewind anim 0xF5 (clip 73, looping); otherwise by the direction atan2(−flip, spin) of the prewind (the spin's sign flipped when `Rider+0x320` is set), one of eight: beyond ±157.5° 0xF7 (clip 75), (112.5°, 157.5°] 0xFD (81), (67.5°, 112.5°] 0xF8 (76), (22.5°, 67.5°] 0xFC (80), below −112.5° 0xFB (79), [−112.5°, −67.5°) 0xF9 (77), [−67.5°, −22.5°) 0xFA (78), the rest 0xF6 (74). These are update kind 7 (`anim_kind_prewind`, `0x104358`): the clip held at the prewind's size (the larger of the two) × its length. The table has five columns, by `Rider+0x328` (0–2 the same; 3 and 4 the rail modes).
- **The takeoff** (the same function with `0x43D440`, at the jump): 0x10C (clip 96) with no prewind, else the spin start of its direction (0x10E, 0x114, 0x10F, 0x113, 0x112, 0x110, 0x111, 0x10D in the order above). With a prewind, `state_air_enter` sets its rate to (1 + 0.500259·stat) × the faster of the rotation's rates / 7.
- **In the air**, after the rotation step, unless a grab's anim plays (or the wall turn's 0x120): with an adjustment, unless a category-9 anim (a takeoff or spin start) plays, the tilt toward the smoothed shares `Rider+0x298`/`+0x28C` (0x129–0x130 by the direction atan2(flip, spin), eight sectors as above; update kind 11, below). With none:
  - a rotation just started (phase 3 before, 0 or 1 now): its start by the D-pad's direction atan2(flip, spin): beyond ±157.5° 0x10E (left), (112.5°, 157.5°] 0x112, (67.5°, 112.5°] 0x110 (up), (22.5°, 67.5°] 0x111, below −112.5° 0x114, [−112.5°, −67.5°) 0x10F (down), [−67.5°, −22.5°) 0x113, the rest 0x10D (right) (clips 97–104; category 9), at (1 + 0.500259·stat) × the faster rate / 7;
  - phase 0 with no targets (a rotation let go before it began): the idle 0x11F (update kind 12: clip 115 once, then 116 looping);
  - phase 1, with the flag `+0x44` set (an axis added while turning, or a grab), a category-2 anim playing (the idle or a turning loop), the targets not reached, and the anim at its end this tick (`anim_layer_at_end`, `0x312810`) or the idle: the turning loop toward what remains (the signs of target − angle): (22.5°, 112.5°] 0x125, beyond 112.5° or −157.5° 0x126, [−67.5°, 22.5°] 0x127, the rest 0x128 (clips 122–125, looping);
  - entering phase 2: the finish of what plays (0x10D, 0x116, 0x11B, 0x121 → 0x132; 0x10E, 0x117, 0x11C, 0x122 → 0x133; 0x10F, 0x11D, 0x123 → 0x134; 0x110, 0x118, 0x119, 0x11E, 0x124 → 0x135; 0x111, 0x125 → 0x136; 0x112, 0x126 → 0x137; 0x113, 0x127 → 0x138; 0x114, 0x128 → 0x139; anything else → 0x11F; clips 127–134), at its length (`anim_length`, `0x3124B8`) / the time the rotation needs — per axis the angle left / max(speed, 5x + 7.5(1 − x)), x the angle left / 2π, the larger of the two, / (1 + 0.500259·stat), halved while `+0x2EC` runs — at most 2 (2 when under 0.001 s);
  - otherwise, with a landing predicted: from the idle, once the landing is no further than the length of 0x131 (clip 126, 0.5 s), 0x131 at that length / the time left (at most 2; 1 under 0.001 s); from 0x131, back to the idle if the landing has moved further off.
- **The tilt** (update kind 11, `anim_kind_tilt`, `0x1043F8`): two sub-clips, the anim's own clip held at m × its length and a loop (anims 0xA5–0xAC: 0x129 clips 135/143, 0x12A 141/149, 0x12B 138/146, 0x12C 142/150, 0x12D 136/144, 0x12E 140/148, 0x12F 137/145, 0x130 139/147), m = min(1, max(|`+0x28C`|, |`+0x298`|)); the loop weighs 0.75m + 0.25 and the held clip the rest.

So on a plain jump the takeoff's last frame holds to the landing; a spin plays its start, holds its last frame while it turns, then its finish timed to end with the rotation; and after a grab its anim holds to the landing.

## Grabs and their anims

The grab state machine (`grab_state`, `0x1352A8`, on the air state's object: `+0x04` phase, `+0x08` the grab) runs each air tick on the grab index and Square, and plays the grab's anims on layer 2 (records `0x446590`: categories 0x12 start, 0x13 tweak, 0x14 Uber). An anim's **markers** (`docs/formats/rider.md` §6) set bits as its time passes them (`anim_add_marker`, `0x313798`; the bits at the track instance's `+0xB0`), and the machine reads them: 0 the hands reach the board, 1 the pose to hold, 2 safe to land, 3 done. Its playback rate is 1 + 0.29988·stat (`rider_trick_anim_rate`, `0x120038`), set in the instance's `+0x90`.

- **0**: a new grab plays its start anim (record +0). Let go before marker 0: the anim's rate is set to −1 (it plays back) and anim 0x11F starts (the air idle, clip 115 then 116 looping, update kind 12). The same grab held past marker 0: phase 1.
- **1**: at marker 1, `trick_start` with the grab's trick, the rate set to 0 (the pose holds), the layer-1 anim (record +2) started: phase 2.
- **2**: let go (or another grab): `trick_end`, layer 1 faded, the rate restored so the anim plays on through its release: phase 5. Square: layers 1 and 2 fade (0.1 s), and the tweak anim (record +6) plays, or, while the trick level's timer `+0x2F0` runs and the rider may (`+0xB2C` bit 0), the grab's Uber anim (`grab_uber_anim`, `0x150208`): phase 3.
- **3**: held with Square to marker 1: the rate 0, `trick_start` with the tweaked trick (record +0xA) or the Uber's (`grab_uber_trick`, `0x150468`), and its layer-1 anim (record +8, or `0x150338`): phase 4. Let go earlier, it waits for marker 1, 2 or 3, then starts and ends the trick at once: phase 5.
- **4**: let go: `trick_end`, the rate restored: phase 5.
- **5**: once layer 2 is back in category 2 or marker 3 has passed: phase 0, or with an Uber playing and Square and a grab with Ubers held, the next Uber (phase 3).

**The overlays** on layer 1 (which the blender lays over layer 2 by its weight, [anim.md](anim.md)): at the hold pose the grab's loop (record +2: Method clip 178, Mute 179, Stalefish 180, Indy 177, Nosegrab 181, Tailgrab 182; 30 frames, update kind 2), at the tweak's pose its loop (record +8: 199, 200, 201, 198, 202, 203) or the Uber's (its list entry +2, `0x150338`: Method's first clip 281), each at the grab rate, fading in over its blend (0.23 s). Let go they fade out over 0.33 s (`0x311BB0` on layer 1), into a tweak over 0.1 s (layer 2 too), and at the air state's exit over 0.33 s. The other nine grabs have none.

It returns whether a grab anim (categories 0x12–0x14) plays; while one does, no new rotation starts and the stick doesn't adjust. `trick_start` keeps the hold time running from a grab into its tweak; `trick_end` stops it and remembers the trick for the name, so a tweaked grab is named by its tweak alone. **The grabs' anims** (by grab index, start / tweak clip): Method 166 [markers 7, 14, 20, 21] / 187 [6, 12, 19, 18], Mute 167 / 188, Stalefish 172 / 193, Indy 163 / 184, Nosegrab 168 / 189, Melancholy 165 / 186, Stiffy 174 / 195, Lein 164 / 185, Swiss Cheese 175 / 196, Tailgrab 176 / 197, Stalemasky 173 / 194, Seatbelt 169 / 190, Chicken Salad 162 / 183, Spaghetti 171 / 192, Shifty 170 / 191 (start clips 29 frames, Nosegrab 32; every marker is in `ssx3_ride::trick`). **Uber lists** (record +0xC count, +0x10 pointer; 8 bytes each: anim, layer-1 anim, trick id, a value 0, 10,000 or 15,000): six per grab, picked by `grab_uber_index` (`0x14FF18`) from a table at `0x5308C0` by the rider's class and flag, one column for trick levels above 4; four characters have their own for Method and Tailgrab (anims 0x9F–0xA2, tricks 0x51–0x54). Method's first Uber is clip 231 (50 frames, markers 10, 20, 38, 28).

**The landing** (`air_touchdown`): it crashes with a start anim between markers 0 and 2, a tweak or Uber before marker 2 (category 0x15 before marker 3), or the board upside down. So a grab must be let go, and its anim played on to marker 2, before the board touches down.

## The trick object (`Rider+0x790`)

**Grabs:** each grab index has a 20-byte record at `0x45AADC`: +0 its trick id, its anims, +6 its tweaked id (16 more), and for six grabs a list of six Ubers (+0xC). By index: Method (4), Mute (5), Stalefish (6), Indy (3), Nosegrab (7), Melancholy (12), Stiffy (9), Lein (11), Swiss Cheese (17), Tailgrab (8), Stalemasky (16), Seatbelt (13), Chicken Salad (10), Spaghetti (15), Shifty (14). Ubers: Method 47–52, Mute 53–58, Stalefish 35–40, Indy 41–46, Nosegrab 65–70, Tailgrab 59–64; which one is picked depends on the character and the trick level (`0x150468`, `0x14FF18`, special cases for four characters).

**The trick table** (`0x530000`, 8 bytes per trick id: points when the trick starts, points per second held): grabs 200 (Method, Mute, Stalefish, Indy), 250 (Nosegrab, Tailgrab, Stiffy), 300 (Chicken Salad, Lein, Melancholy, Seatbelt, Spaghetti, Stalemasky, Swiss Cheese), 350 (Shifty), each 400 a second; tweaked grabs 200 and 500 a second; Ubers 1,000, 2,000 or 2,500 (levels 1–3, in pairs) and 3,000 a second. **Names** by id at `0x43CD60` ("Indy", "SINFUL Indy", "Springer", …); spin names ("180" … "1800") and rail names ("50/50 Rail", "Bonk", …) just before.

**The accumulator** `trick+0x14` holds the jump's points / 10,000:

- A trick starting (`trick_start`, `0x119708`): + its points / 10,000; its rate / 600,000 per tick is stored (`+0x3C`) and added each tick while held (`trick_tick`, `0x117C28`), with the hold time `+0x40`.
- Spin and flip (`trick_set_spin` `0x119898`, `trick_set_flip` `0x1198D8`): the air state sets the total angle; the accumulator follows its absolute value at 0.1 and 0.18 per whole turn (1,000 and 1,800 points). Turning back takes it away again.
- On a rail (`trick+0x24`, started by `0x119A38` from the rail state): + 5×10⁻⁵ per cm (50 points a metre), and a bonus (`+0x1C`) at 2×10⁻⁴ per cm while the board is upside down.
- Handplants (`trick+0x6C`, started by `0x119938` from state 0xC): 500 points a second; `trick+0x78` (started at take-off, `0x119BF0`) 500 a second; `trick+0x2C` (`0x1199F8`, from the rail state) 100 a second.

**Milestones** (`0x119210`, tables of (threshold, points)): air time (`trick+0x30`) 6 s 5,000, 8 s 5,000, 10 s 10,000 (`0x459A00`); a grab held 3 s 4,000, 6 s 2,000, 9 s 1,000 (`0x459A20`); along a rail 100 m 1,000, 120 m 3,000 … 300 m 50,000 (`0x459B68`); `+0x2C` 5 s 1,000, 10 s 2,000, then 4,000 every 5 s to 120 s (`0x459A40`); `+0x78` 2,000 each second from 2 to 12 s (`0x459B08`). They go to `trick+0x84`.

**The end of a jump** (`trick_sequence_end`, `0x11A228`, from the landing `0x10E910` and the rail catch): the trick's descriptor (8 bytes: spins, flips, grabs) is matched against 24 named combinations for a bonus (`0x11B1A8`, table `0x43D208`) and against the last ten landed (`0x1190F0`, a ring at `trick+0xA8`) for the **repeat count** r (zero when a rail or handplant was involved, and for a plain jump). The meter gains `trick+0x14` / (r + 1) (`rider_meter_add`, `0x10E098`); the score gains the points — round to tens of (accumulator × 10,000 × the multiplier `+0x18` × `+0x1C4`) — divided by r + 1 and rounded down to tens, plus the bonus (`+0x1C`) and the milestones. The multiplier is 1 unless raised by `0x119448`; `+0x1C4` is 1. Totals and records for the results go to `+0x110`…`+0x19C`. A landing that crashes scores nothing.

**Combos** (`trick+0x9C` tricks, `+0xA0` pot, `+0xA4` timer, negative for none): a scored landing (`trick_combo_add`, `0x117638`) adds one trick and its points / (repeats + 1) × (tricks + 10) × 0.05, held within 0.5–2, to the pot, and the timer is set to −1; then, unless the sequence ends on a rail or handplant, with points or no timer the timer is at least 1.5 s (`0x117708`). It counts down only on the ground (physics mode 0, not state 1: not in the air or on a rail, `trick_tick`); when it runs out (`trick_combo_end`, `0x117718`) a combo of more than one trick pays its pot into the run's score (`+0x198`), with records of the longest and best, and resets (`0x1175F8`).

**Late tricks** (`trick_air_start`, `0x119C98`, at each rotation started in the air): the jump so far is described (`trick_piece_end`, `0x11A168`: its named combination's bonus added, it goes into the repeat history); with points already, the trick starts over as a late one: the stance at that moment (`+0x00`), the "Late" flag (`+0x08`), the spin and flip totals and the grab memory cleared, the hold stopped. The points so far stay in the accumulator.

## Names

**The descriptor** (`trick_descriptor`, `0x11A8C8`, two words) of an air trick: the spin total (`trick+0x34`, negated when the jump started switch) and the flip total (`+0x38`) rounded to multiples of 180°, giving half turns h and flips f (the flip's 180s / 360). A flip with three half turns of its own is corked (counted c, each taking three). Word 0: bits 7–9 the stance prefix (5, 6 from a nose or tail press, 2/3 from a rail, 4 late, 1 switch); a named rotation from the table at `0x43CF88` (rows h, + 14 for a positive spin or h > 14; columns f, + 5 for a back flip or f > 5; 29 × 11 bytes; past it, "???") in bits 22–27; without one: bits 10–11 the side (1 FS for a spin ≤ 0, 2 BS), bits 12–15 h if there are no flips, 16–18 f, 19–21 the flip kind (1 front, 2 back; 3 Rodeo, 4 Misty when every flip is corked); bits 28–31 h again with flips, unless h = 3f or h ≥ 15. Word 1: bits 3–9 the first grab's trick, bit 10 a second, bits 11–17 the second (two exactly; with three, bits 10–11 both, which spells "Combo Grab"), bits 24–26 the ending (2 "To Fakie" landing switch from a regular start, 1 "Air" for grabs alone, 3–5 to a rail or press), bits 27–31 a named combination. Rails, handplants and presses use other fields (rail kind and spin in word 0 bits 0–6; handstands, handplants, presses in word 1). A jump with no rotation and no grab has none (no repeats, no named combination).

**The grab memory** (`trick_remember_grab`, `0x119068`, `trick+0x60`, at each `trick_end`): the first three grabs ended, the same one again in a row counting once.

**The name** (`trick_name_spell`, `0x116950`) strings the words for the fields together in order: rail kind, rail spin, stance prefix ("Switch", "Late", "Rail To", …), side ("FS", "BS"), spin ("180" … "2520"), flip count ("Double", "Triple", "Quad", "5x"), flip kind ("Front Flip", "Back Flip", "Rodeo", "Misty"), named rotation (`0x43CBE0`: "Crippler", "Egg Flip", "Mc Twist", "Haakon Flip", … "Flip A Nator"), spin with flips, first grab, "To Late" between two grabs, second grab, handstand, handplant, press, ending ("Air", "To Fakie", "To Rail", …), named combination. **Named combinations** (`trick_named_combo`, `0x11B1A8`, 24 at `0x43D208`, 16 bytes: name, points, then the side, spin, flips, flip kind, spin with flips, first and second grab to match): a particular rotation with a particular Uber, 10,000 to 30,000 points added to the accumulator (so to the score and meter), the descriptor then holding only the name: the soundtrack's artists ("Da Housecat" is FS 540 G-Money, "Thrice", "MxPx", "Placebo", …).

**The meter** (`rider_meter_add`, `0x10E098`; nothing in drain mode 3): a gain counts only if its kind is in the rider's mask (`+0xB28`, 0x1F in a race); the meter is held within 0–1. A gain that fills it (with `+0xB2C` set) makes the **trick level** `+0x2F4` at least 1 and, at levels 1–9, its timer `+0x2F0` at least 20 s (a message when the timer starts). A loss (a negative gain) at levels up to 9 stops the timer. **Each tick** (`rider_meter_tick`, `0x1200D0`, the step × `+0x300`, 1): the timers `+0x2E8` and `+0x2EC` count down (`+0x2EC` not in the air below a tick); the level's timer counts down, but in the air (or a handplant) it isn't let fall below a tick, so it can't run out mid-jump (a message when it does); at level 10 the meter is held full, and when the timer runs out the level drops to 5 with 20 s more; otherwise by the drain mode `+0x304` (1 in a race, `0x11B698`): 0 full, 1 −0.005/s, 2 −0.024/s (not while respawning), 3 untouched. **At a clean landing** (`rider_land_tricks`, `0x10E910`) the level rises by the Ubers landed (to 10 at most, which sets the timer to 60 s), then the meter gains the trick's share; a gain clears `+0x2EC`. Boost drains the meter directly (`rider_boost`), not at level 10, so it leaves the timer alone. Ubers can start while the timer runs (`grab_state`).

**Which Uber** (`grab_uber_index`, `0x14FF18`): six grabs have Uber lists (Method, Mute, Stalefish and Indy six; Nosegrab and Tailgrab eleven, ids 71–75 and 76–80, 3,000 points and 4,000 a second). The table at `0x5308C0` (0x1FE bytes a character, 6 a grab: two indices and two masks) gives each character one for trick levels up to 4 (index 0 or 1) and another above 4 (2–10): Moby's are Method 1/3, Mute 0/2, Stalefish 0/2, Indy 1/2, Nosegrab 0/7, Tailgrab 1/3, and so on (`ssx3_ride::trick`). Four unlockable characters (`0x14A0B0` = 20, 24, 25, 28) have their own anims for one grab.

## Functions

| Address | Our name | Status | What it does |
|---|---|---|---|
| `0x10E098` | `rider_meter_add` | read | Above. |
| `0x10E910` | `rider_land_tricks` | read | The landing: ends the sequence (`0x119D40`), raises the trick level by new Ubers, adds the meter, messages. |
| `0x119D40` | `trick_land` | read | Ends the sequence, keeping a rail or handplant state. |
| `0x119E38` | `trick_takeoff_end` | read | Ends a sequence at a take-off. |
| `0x119C98` | `trick_air_start` | read | Starts a jump's sequence. |
| `0x11A228` | `trick_sequence_end` | read | Above. |
| `0x119708` | `trick_start` | read | Above. |
| `0x1197D8` | `trick_end` | read | Counts the trick (grab, tweaked, Uber), its hold time. |
| `0x119898`, `0x1198D8` | `trick_set_spin`, `trick_set_flip` | read | Above. |
| `0x117C28` | `trick_tick` | read | Each tick: the combo timer, air time, hold, rail and other rates, milestones, statistics. |
| `0x117718` | `trick_combo_end` | read | Above. |
| `0x117838` | `trick_sequence_reset` | read | Clears the sequence; multiplier 1. |
| `0x117900`, `0x117908`, `0x117948`, `0x117990` | — | read | The accumulator; the bonus, the base and the scored points, rounded to tens. |
| `0x119068` | `trick_remember_grab` | read | The first three grabs (*Names*). |
| `0x11A8C8` | `trick_descriptor` | read | *Names*. |
| `0x116950` | `trick_name_spell` | read | *Names*. |
| `0x11A168` | `trick_piece_end` | read | *Late tricks*. |
| `0x117638`, `0x117708`, `0x1175F8` | `trick_combo_add`, `trick_combo_timer_at_least`, `trick_combo_reset` | read | *Combos*. |
| `0x119BF0`, `0x132A30` | `trick_stall_start`, `state_stall_input` | skim | State 0xB, reached by the jump to a target (`rider_jump_to_target`, Circle in the air near one): a stall (`Rider+0x32C` 1–6, balanced with the stick while Circle is held, scoring 500 a second with milestones, `trick+0x78`). |
| `0x1190F0` | `trick_repeats` | read | Above. |
| `0x119210` | `trick_milestone` | read | Above. |
| `0x119448` | `trick_multiplier` | read | Raises the multiplier. |
| `0x11B1A8` | `trick_named_combo` | read | Above. |
| `0x1352A8` | `grab_state` | read | The grab state machine (*Grabs and their anims*). |
| `0x133308` | `state_air_input` | read | The air state (*Spins and flips*): the reset and rail checks, the sub-state, the grab, the rotation, the adjustment, the anims (*The air state's anims*). |
| `0x12EE30` | `rider_anim_by_prewind` | read | The crouch's and the takeoff's anim by the prewind's direction, from a table of nine directions × five modes. |
| `0x133128`, `0x134CB0` | `state_air_enter`, `state_air_exit` | read | Above. |
| `0x134DD0` | `air_apply_rotation` | read | Turns a frame by the drawn rotation (each pose in the air; at the exit, the root). |
| `0x135B30` | `air_rotation_start` | read | Above. |
| `0x135BE0`, `0x114DB8` | `air_wall_turn`, `rider_wall_turn_check` | skim | Near a wall or quarter pipe, turns the rider round (switching stance) and plays anim 0x120. |
| `0x135CB0`, `0x135DB0` | `air_spin_times`, `air_flip_times` | read | The time to finish the step under way and one more: remaining (less a step if over one) / speed, step / speed, both / (1 + 0.500259·stat), halved while `+0x2EC` runs. |
| `0x1158B8` | `snap_to_eight` | read | `(step, dead zone, …, a, b)`: zeroes values within the dead zone, then points (b, a) at the nearest multiple of the step, keeping its length, each within ±1; under 0.001 → 0. |
| `0x114CC0`, `0x115168` | `rider_switch_if_backwards`, `rider_switch_stance` | read | Riding switch, above. |
| `0x120038` | `rider_trick_anim_rate` | read | 1 + 0.29988 × a rider stat. |
| `0x150208`, `0x150468`, `0x14FF18` | `grab_uber_anim`, `grab_uber_trick`, `grab_uber_index` | read | A grab's Uber: its anim, its trick, which of the six. |
| `0x226BA8` | `input_map_names` | read | Registers the control map's action names by index. |
| `0x150598`, `0x1505B0` | — | read | The trick table's points and rate. |
| `0x150188`, `0x150468` | — | read | A grab's trick id; a grab's Uber for a character. |
| `0x1276F0` | `player_grab_index` | read | The grab index from the control map. |
| `0x127998` | `player_make_input` | skim | Packs the player's pad words from the control map. |
| `0x320710`, `0x320BD0` | — | read | Evaluates a control-map action. |

## In the port

The descriptor, the names, the named combinations, late tricks and combos are the game's (`ssx3_ride::trick_name`; a rail's points join the combo when it's left, the port's own). The trick level, its timer and the per-character Ubers are the game's too (`Tricks::meter_add`, `meter_tick`; the board carries the character). `ssx3_ride::air` transcribes the rotation (phases, rates, the adjustment, the prewind, the takeoff, the times) and the air state's anims (the crouch and takeoff by the prewind, the starts, loops, finishes, tilts, idle and landing, with their clips, kinds and rates; the landing predicted at the takeoff, `Board::predict_landing`), and `ssx3_ride::trick` the grab state machine with each grab's anim markers, the trick starts and ends, the scoring as above (the grabs by button combination with their points, rates, names and tweaks, a grab's first Uber, the rotation by pieces as it turns, the air-time and hold milestones, rails by length with their milestones, the meter gaining the points / 10,000, the repeat penalty) and the landing's crash rules. The landing turns the board's heading by the drawn spin and switches the stance when it lands backwards (`Board::switch_stance`). The game crate plays the grab and air anims at the trick's time. Not transcribed: the multiplier, handplants, stalls, the four unlockable characters' own Ubers, the late spin, the board press, the wall turn, the spin on the ground after a landing, with the grabs' layer-1 overlays laid over the pose by their weight. Goofy riders and riding switch are the game's: the stance flag (`Board::stance`) mirrors the clips, turns the model round on the board (the lean tilting in the board's own frame), and flips the side of the carve, brake and air anims.
