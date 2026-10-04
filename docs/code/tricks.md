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

The player's pad words are packed from these by `0x127998` (`player_make_input`): the grab index (0–14, the first `TrickN` true, or −1) in byte 2 (`0x1276F0`).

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

**Combos:** after a landing a combo timer (`trick+0xA4`) counts down on the ground; another trick before it runs out continues the combo, and when it ends with more than one trick its points (`+0xA0`) are added (`0x117718`).

**The meter** (`rider_meter_add`, `0x10E098`): clamped to 0–1, gains of a kind allowed by the rider's mask (`+0xB28`). Reaching 1 raises the trick level `+0x2F4` (up to 9) and starts a 20 s timer `+0x2F0`; a landing with new Ubers raises the level by their number, and at level 10 the meter is held full for 60 s (`rider_meter_tick`). Ubers are available while that timer runs (the grab state machine, `0x1352A8`).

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
| `0x119068` | — | read | Remembers the last three grabs (for the name). |
| `0x1190F0` | `trick_repeats` | read | Above. |
| `0x119210` | `trick_milestone` | read | Above. |
| `0x119448` | `trick_multiplier` | read | Raises the multiplier. |
| `0x11B1A8` | `trick_named_combo` | read | Above. |
| `0x1352A8` | `grab_state` | read | The grab state machine in the air: the grab's anims by phase, starting and ending tricks, the tweak, the Uber when the timer runs. |
| `0x150598`, `0x1505B0` | — | read | The trick table's points and rate. |
| `0x150188`, `0x150468` | — | read | A grab's trick id; a grab's Uber for a character. |
| `0x1276F0` | `player_grab_index` | read | The grab index from the control map. |
| `0x127998` | `player_make_input` | skim | Packs the player's pad words from the control map. |
| `0x320710`, `0x320BD0` | — | read | Evaluates a control-map action. |

## In the port

`ssx3_ride::trick` scores as above: the grabs by button combination with their points, rates, names and tweaks, a grab's first Uber, the rotation as it turns, the air-time and hold milestones, rails by length with their milestones, the meter gaining the points / 10,000, and the repeat penalty. Not transcribed: the named combinations, combos across jumps, the multiplier, handplants, the trick levels (the port's Uber needs a full meter), and when the game counts a landing as a crash.
