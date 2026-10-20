# The back end: races, the career, money, rewards

The game's state behind the menus, "BE" in the executable's tags (PLAN.md Phase A, first pass, 2026-10-06): what race is set up and who rides it, the ten characters' save data (money, stats, medals, outfits, unlocks), the prize money, and the career's unlock rules. The rules the player meets are read in full (prizes, prices, medals, unlock conditions, the AI's trick scores, the difficulty's drift); the menus' plumbing, the saves, the options and online play are skimmed.

The area's real start is about `0x1448D8`. The functions before it (`0x140680`–`0x1448B8`) are the riding area's tail: the rider's construction pieces and effect destructors (listed at the end).

## The library and its interfaces

`be_library` (`0x14DC80`) returns the library, a singleton (gp−0x1F04, `0x4A0B6C`; tag `BELibrary`). Its first call runs `be_library_init` (`0x149860`): `chardb_load` (below), the default records table copied from `0x43F728` to `0x535618` (0xA28 bytes), and the fourteen interfaces created. It then makes three mode objects (8 bytes: an id and a vtable; `0x5302A8`[0..2]) and enters mode 0.

**Everything else reaches the back end through `be_interface(library, id)`** (`0x14DD58`, 824 callers, none inside the area): it asks the current mode (gp−0x1EFC) for interface `id` (the mode's `+0x0C`, a switch over 0–13). All three modes return the same singletons. The interfaces' functions are plain functions that take the interface as `this`; only four methods are virtual.

An interface is 0x10 bytes or more: `+0x08` editable (the modes set it), `+0x0C` the vtable: `+0x0C` commit (the working copy into the live one), `+0x14` revert (the live copy into the working one; also called to reload), `+0x1C` save to a stream, `+0x24` load from one. The defaults (`0x15BB70`–`0x15BB88`) do nothing. So the menus edit a working copy and the race reads the live one.

| Id | Tag | Created by | Global | Data (working → live) |
|---|---|---|---|---|
| 0 | `BENewRaceInt` | `0x1448D8` | `0x4A0B34` | the race setup, `0x5355C8` → `0x52FFB0` (0x48 bytes) |
| 1 | `BENewPlayerInt` | `0x145970` | `0x4A0B40` | the six player slots, `0x5349E0` → `0x535520` |
| 2 | `BECharInt` | `0x14EDD8` | `0x4A0B88` | the character records (charDB, `0x530370`) |
| 3 | `BECharInt` | `0x147F78` | `0x4A0B44` | the stats, `0x534F38` ↔ the profiles' `+0xBDF` |
| 4 | `BEOptionInt` | `0x14F250` | `0x4A0B8C` | the options (`0x535010`, `0x535298`) |
| 5 | `BESaveInt` | `0x1526A8` | `0x4A0B9C` | the save buffers |
| 6 | `BEBAGTInt` | `0x14F970` | `0x4A0B90` | the trick assignments, `0x5308C0` ↔ the profiles' `+0xBE6` |
| 7 | `BENetworkInt` | `0x14E0E0` | `0x4A0B84` | the setup sent to the other console |
| 8 | `BEScoreInt` | `0x1549B8` | `0x4A0BC8` | results, records, career bests |
| 9 | `BEBoltInt` | `0x14ABE0` | `0x4A0B48` | outfits ([rider.md](rider.md)) |
| 10 | `BEMissionInt` | `0x153310` | `0x4A0BB8` | collectibles and big challenges |
| 11 | `BEEconInt` | `0x150948` | `0x4A0B94` | money |
| 12 | `BEAggressionInt` | `0x155AC0` | `0x4A0BCC` | rivalries |
| 13 | `BERewardInt` | `0x156A30` | `0x4A0BE4` | unlocks; the rewards file (`0x4C3898`) |

**Modes** (`be_set_mode`, `0x14DE68`, 18 callers in the front end and the GameModule: the old mode's `+0x1C` clears every interface's editable flag, the new mode's `+0x24` sets its own list). Mode 0 (tag `BEPreRace`, vtable `0x45A838`) makes everything editable except Score and Mission; mode 1 (`BERace`, `0x45A808`), during a race, only Option, Score, Bolt, Mission, Econ, Aggression, Reward and Save; mode 2 (`BEPreRace`, `0x45A7D8`) the same as mode 0 without NewRace. With NewPlayer not editable, its commit (`0x145A98`) passes on only each slot's name (12 bytes) and flag bit 1.

`be_save` (`0x14DF08`) writes the current mode (4 bytes), then each interface's `+0x1C`; `be_load` (`0x14DFA8`) the reverse.

## The race setup (NewRace, id 0)

| Field (`0x5355C8`; live `0x52FFB0`) | |
|---|---|
| `+0x00` | int[6]: the slot at each position (`newrace_slot_at`, `0x147798`, reads the live one) |
| `+0x18` | int[6]: the inverse |
| `+0x30` | riders in all: `+0x34` + `+0x38` + `+0x3C` |
| `+0x34`, `+0x38`, `+0x3C` | humans; an extra rider (1 in free ride); AI riders |
| `+0x40` | the event (index into the events table) |
| `+0x48`, `+0x49`, `+0x4A` | bytes: the kind (0–6), the mode (0 World Circuit, 1 Quick Play, 2 Multiplayer), the event type (0–13) |

**Kinds** (names at `0x43E3CC`, 60 bytes each): 0 Race, 1 Slope Style, 2 Big Air, 3 Half Pipe, 4 Free Ride, 5 Time Challenge, 6 Points Challenge. Each mode allows kinds by seven flag bytes (`0x43E300`, 67-byte records with the mode's name): all for World Circuit and Quick Play; Multiplayer has no Free Ride.

**Event types** (`0x43E578`, 84 bytes: the kind, then the name): 0 Race, 1 Slope Style, 2 Half Pipe, 3 Big Air, 4 Rival Time Chall., 5 Rival Points Chall., 6–8 Time Chall. Peak 1–3, 9–11 Points Chall. Peak 1–3, 12 Free Ride, 13 Mission. `newrace_type_of_event` (`0x145870`; a jump table at `0x459D50`; called by three front-end screens, `0x1F64D8`, `0x1F6F78`, `0x207478`) maps an event to its type: events 0–4 race (0), 5–7 slope style (1), 8–10 big air (3), 11–13 half pipe (2), 14–16 and anything past free ride (12). `0x1458C8` (inside the same Ghidra function, its own jump table at `0x459DA0`; no call or pointer to it found) maps a type to its kind: 0 → 0, 1 → 1, 2 → 3, 3 → 2, 4 → 5, 5 → 6, 12 and 13 → 4, the peak challenges 6–11 and past 13 → 0, where the types' table gives 6–8 kind 5 and 9–11 kind 6. Ported as `ssx3_hud::overlay::event_type_of_event` and `kind_of_event_type`; the port's races still set up type and kind 0, since only races run.

**The events** (`0x43D550`, 23 records of 100 bytes):

| Offset | |
|---|---|
| `+0x00` | the id (0–21; 22 is the debug track) |
| `+0x04`, `+0x24` | the name (32 bytes), the short name (16) |
| `+0x34` | the code: the area letter A–E, the type (`RA` race, `SS` slope style, `BA` big air, `HP` half pipe, `BC` back country), a number (`ARA1` Snow Jam) |
| `+0x44` | the world (`BAM`) |
| `+0x54` | **the peak** (0–2): Snow Jam, Metro-City on peak 1; Ruthless Ridge, Intimidator on 2; Gravitude on 3 |
| `+0x58` | 1 for the five stations (Green Base, Blue Base, Yellow Mid, Red Mid, Black Top) |
| `+0x5C` | the order (`0x144CE0` finds an event by it; −1 for the debug track) |
| `+0x60` | 0–2, unknown |

Events 0–4 are the races, 5–7 slope style (R&B, Style Mile, Kick Doubt), 8–10 big air (Crow's Nest, Launch Time, Much-2-Much), 11–13 half pipe (The Junction, Schizophrenia, Perpendiculous), 14–16 back country (Happiness, Ruthless, The Throne), 17–21 the stations. A second table (`0x43DE54`, 24 bytes: a name of 16, a type, an id) lists the world's areas: the 17 events (type 0), the stations `A`–`E` (1), the gates between areas (`EBC3_E`, …; 2), `TRANSP` (3) and the skies `ASKY`–`ESKY` (4).

**Who rides** (`newrace_set_kind`, `0x144DF0`, returns 0 when the mode doesn't allow the kind). One human, or two in Multiplayer. A race gets 5 AI (4 in Multiplayer). Slope style gets 1. Half pipe and the challenges get 1 for a rival challenge outside Multiplayer, else none. Big air leaves the count as it was. Free ride is one human, no AI and the extra rider, and turns slot 1 into a computer (`0x147828`); leaving it undoes that (`0x147898`). Choosing kind 5 sets type 4. `newrace_set_ai` (`0x144D98`) reports whether the count is within the mode's and kind's maximum (`0x43D4F8`: 5 for a race, 1 for the challenges, else 0; 0 in Multiplayer). `newrace_set_mode` (`0x145108`) and `newrace_set_type` (`0x1451E8`) reset the counts the same way.

**The AI's scores in the trick events** (`newrace_ai_score`, `0x1453D0`, called by `0x239978` for every AI rider and heat). A table at `0x440738` (30 records of 16 bytes: event, heat 1–3, five scores ÷ 100, a time) gives AI rider k (0 the best) its score for the heat: the table's value × 100 × a factor, jittered by (rand % 200 − 100) × 0.0005 (±5%), rounded down to a multiple of 20. The factor is 1.0 for the best AI rider; for the others it is 0.9 at difficulty 0, 1.0 at 1 and 1.2 at 2 (the freestyle difficulty, `newplayer_difficulty(0)`, below). In World Circuit each heat is drawn on its own; elsewhere heats 2 and 3 copy heat 1. For R&B, heat 1: 250,000, 120,000, 50,000, 35,000 and 20,000.

The record's last short is **the run's time limit in seconds** (`newrace_event_time`, `0x1454F8`): 90 s for R&B, 75 for Style Mile, 60 for Kick Doubt and big air, 120 for half pipe, 300 for back country. For the timed challenges it comes from their table instead.

**Challenges** (`0x440918`, 18 records of 20 bytes, by type 6–11 and tier 1–3 = bronze, silver, gold): `+0x04` the target × 100 (`newrace_challenge_target`, `0x1455D0`; a time in ms or a score), `+0x06` the time limit in seconds (`0x145600`; × 60 into ticks), `+0x08`… four splits (`0x145668`), `+0x12` the prize ÷ 100 (`0x145630`). Time Challenge Peak 1: 80,000, 76,000 and 67,000 (80.0, 76.0 and 67.0 s if ms); Points Challenge Peak 1: 130,000, 350,000 and 700,000 points in 720 s. The game's setup (`0x23BFA8`) picks the tier above the best medal the character holds: bronze first, then silver, then gold.

**The platinum targets** (`newrace_platinum_target`, `0x1456A0`, a short per event at `0x440A80`): a race's in seconds (Snow Jam and Metro-City 150, Ruthless Ridge 160, Intimidator 165, Gravitude 160), the trick events' × 100 (slope style 1,000,000, 1,000,000, 1,200,000; big air 200,000 each; half pipe 700,000, 800,000, 900,000); back country 165, 195 and 155 s for the rival time challenge and 400,000, 500,000 and 600,000 points for the rival points one.

## Player slots (NewPlayer, id 1)

Six records of 0x1C bytes (working `0x5349E0`, live `0x535520`, defaults from `chardb_load`: character 4, flag bit 1):

| Offset | |
|---|---|
| `+0x00` | the name (12 bytes) |
| `+0x0C` | the profile (−1: empty) (`0x1472C8` sets it, clearing the computer bit; `0x147318` reads it) |
| `+0x10` | flags: bit 0 (`0x1477B0`), bit 1 (`0x1474E8`), bit 2 a computer (`player_slot_is_computer`, `0x1477E8`) |
| `+0x11` | the character (`newplayer_character` `0x147398` by position, `0x147488` by slot; set by `0x147338`, `0x147448`) |
| `+0x12` | a byte (`0x1473D0`/`0x147410`, `0x1474A8`/`0x1474C8`) |
| `+0x13` | a byte cleared by `newplayer_init` (`0x145BD8`) and restored by the global save |

`newplayer_nth_used_slot` (`0x146E98`, 87 callers) returns the first (or second) slot with a profile. The functions from `0x145C38` to `0x147BB0` read or change the character save of the slot's character.

**The difficulty drifts.** Each character save holds two difficulties, 0–2 (1 after a reset): `+0x280` with its counter `+0x282`, and `+0x284` with `+0x286` (`newplayer_difficulty`, `0x147CB8`: 0 picks `+0x284`, used for the trick events' AI). `newplayer_difficulty_up` (`0x147D20`) adds one to the counter; at 2 the difficulty rises (at most 2) and the counter returns to 0. `newplayer_difficulty_down` (`0x147E18`) takes one off; at −2 it falls (at least 0). race.md's heats call them on a win by a margin and on a failed heat. Both read profile 0 only, whichever profile rides.

## Characters and stats (ids 2 and 3)

`chardb_load` (`0x149BB8`) builds the bolt manager (`0x14C6A0`), loads the rewards file, clears the live race setup (identity order) and the slots, and reads `data/be/charDB.dbl` (0x550 bytes) into `0x530370`: ten records of 0x88 bytes (0 Moby, 1 Kaori, 2 Allegra, 3 Mac, 4 Zoe, 5 Griff, 6 Elise, 7 Nate, 8 Psymon, 9 Viggo): the full name (32), first and last names (16 each), `+0x40` an int read as the weight (`character_weight`, [rivals.md](rivals.md); 60–85), `+0x44` the stance (1 goofy: Moby, Allegra, Elise, Psymon), `+0x48` an int, `+0x4C` the blood type (`A-`), `+0x5C` 1 for the women, `+0x60` the age, then height and nationality strings, `+0x84` the index. The id-2 functions (`0x14EE28`–`0x14F210`) read these fields for a rider.

It also fills a 15-byte record per character at `0x5302D8`: the index, seven default stats (`0x440B00` + 5: all 5) and seven maxima (all 11). Then every character of the three profile banks is reset (`0x156828`), and a table of int pairs at `0x530000`–`0x5302A4` is set (200/400, 250/400, 300/400, 200/500, 1000/3000, 2000/3000, 2500/3000, 3000/4000, 5000; not traced).

**Stats** (id 3): seven per character and profile, 5–55, bought one point at a time (`econ_buy_stat`, below). The working table `0x534F38` [3 profiles][10 characters][7] is loaded from the profiles by `stats_load` (`0x148098`, the revert; also run by the constructor) and stored back by the commit (`0x147FD8`). By index (the getters' `lb` offsets; named by what reads them, and the character select's `NumAttr0`–`6`, which show 1, 3, 0, 4, 6, 5, 2, are then in alphabetical order): **0 speed, 1 acceleration, 2 tricks, 3 edging, 4 spin, 5 toughness, 6 stability**.

The riding's getters (read 2026-10-10; each `(Stats, rider index, Rider+0xB34)`): `rider_profile` (`0x14A0E0`: the live slot's flag bit 0 when its `+0x0C`, the pad, is set, else 2) and `rider_character` pick the row; a rider whose slot is a computer's (`player_slot_is_computer`, `0x1477E8`: flag bit 2 of the working slot `0x5349F0` + slot × 0x1C, which only free ride's extra rider gets, `0x147828`) gets **0.5**; otherwise the level is `Rider+0xB34` when positive (the rule cheats' 1 or 8, `ai_apply_cheats`, [race.md](race.md)), else the stat ÷ 5 (signed integer division), and the result the level ÷ the maximum (the byte at `0x5302D8` + character × 15 + 8 + index; all 11). By stat and caller: 0 `rider_stat_speed` `0x1494C0` (`rider_speed_cap`; `ground_friction` discards it); 1 `rider_stat_1` `0x1493D8` (`ground_friction`; `ground_push` discards it); 2 `rider_stat_tricks` `0x149690` (`rider_trick_anim_rate`; `rider_meter_add` discards it); 3 `rider_stat_edging_brake` `0x148D80` (`ground_friction`), `rider_stat_3` `0x148E68` (`ride_ground_step`; `ground_side_grip` discards it); 4 `stats_level_4` `0x1495A8` (`state_air_enter`, `state_air_input`, `air_spin_times`, `air_flip_times`); 5 `rider_stat_toughness_mass` `0x148F50` (`rider_mass`), `rider_stat_toughness_punch` `0x149038` (`rider_contact`, the attacker's); 6 `rider_stat_stability_land` `0x149120` (`air_touchdown`), `rider_stat_stability_rail` `0x149208` (`rail_step`), `rider_stat_stability_unused` `0x1492F0` (no caller). What each does to the board: [board.md](../tuning/board.md) §8. `stats_average_level` (`0x148950`) is the mean of the seven levels from the raw table (the points ÷ 5, summed, ÷ 7, at least 1; no computer check): the landing cheer's threshold and the music's rider class.

**Whose stats a race reads.** A human's are its profile's for its character: profile 0 for the first player, in World Circuit and Quick Play alike (the table's only writers are `stats_load` and `stats_set_all`, `code-refs` on `0x534F38`; a stat bought goes into the profile and is reloaded; Quick Play's character select shows the same table). **An AI racer's are profile 2's row for its character, which `riders_create_ai` overwrites for each race** (`ai_set_be_level`, `0x10C9A8`, through `stats_set_all` `0x148AA8`, which writes level × 5 to all seven): level 7 when the set-up's event is on peak 3, 4 on peak 2, else 1 (`newrace_current_peak` `0x144C98`: the events table's `+0x54` for the working set-up's event `0x535608`; the table's peaks, 0 for Peak 1: Snow Jam, Metro-City, R&B, Crow's Nest, The Junction, Happiness 0; Ruthless Ridge, Intimidator, Style Mile, Launch Time, Schizophrenia, Ruthless 1; Gravitude, Kick Doubt, Much-2-Much, Perpendiculous, The Throne 2). The mission rider (`riders_create_mission_rider`) gets level 5. Bank 2 is never saved; a player without a profile (none in a race) would read whatever the last race left there. Ported: `ssx3_rider::stats` (`Stats` on each board; `Race::set_ai_stats`; `ssx3-game` seats yours from `--save`'s profile).

## The character save

Three banks at `0x4A66A8` (profile 0, profile 1, and a third used for the other console's player), each ten records of 0xF88 bytes, one per character. **Money, stats, medals, outfits and unlocks are kept per character.** `charsave_reset` (`0x151670`, for a new career) sets:

| Offset | |
|---|---|
| `+0x000` | 1 |
| `+0x004` | 23 event records of 12 bytes: a byte, then a 64-bit mask of the event's collectibles at `+0x008` |
| `+0x118` | 88 words, one per big challenge: bit 0 available and bit 4 from the challenge's table, bit 1 set, bit 3 done |
| `+0x278` | 64 bits of flags: bits 6–19 set (notices still to show; bits 12 and 13 the peak 2 and 3 passes not yet given, `econ_set_flag` `0x150BF8`; bits 6–8 each peak's rival time challenge shut, 9–11 its rival points challenge, 14–19 the peak challenges of types 6–11: `career_challenge_locked` `0x1464D0`, `career_peak_challenge_locked` `0x146A70`, [frontend.md](frontend.md)) |
| `+0x280`–`+0x286` | the two difficulties and their counters (above) |
| `+0x288`, `+0x28C`, `+0x290` | the outfit items: an index by item id, the count, then 0x20D states of 4 bytes (item id; flags 0x10 worn, 0x02 owned) (`charsave_bolts_init` `0x151AF8`, `charsave_outfit_defaults` `0x151428`) |
| `+0xAC4` | **money** |
| `+0xAC8` | money earned in all |
| `+0xACC` | the events done, a bit per event (`player_event_new` `0x145D38`, [speech.md](speech.md): the DJ's first-time flags) |
| `+0xAD0` | 26 result records of 8 bytes (below) |
| `+0xBA0` | per peak, 8 bytes: medals won in its races, and in its slope style, big air and half pipe |
| `+0xBB8` | eight career-best levels, 0–3 (below) |
| `+0xBC0` | the character |
| `+0xBC1` | ten rivalry records of 3 bytes, one per other character (below) |
| `+0xBDF` | the seven stats (from `0x5302D9` + character × 15) |
| `+0xBE6` | the trick assignments, 0x1FE bytes (`bagt_defaults` `0x1505C8` fills the first 15 records of 6 bytes per character) |
| `+0xDE4` | ten career bests of 8 bytes (value, event) |
| `+0xE38`, `+0xF00`, `+0xF08`, `+0xF30`–`+0xF7F` | cleared; `+0xF28` the milestones granted (bits); `+0xF30` posters owned (43 bits), `+0xF36` cards (116), `+0xF45` art (100), `+0xF52` videos, `+0xF53` figures (28), `+0xF57` characters |

**The outfits on a new career** (read 2026-10-11; ported, `ssx3_save::new_career_outfit`, written by `Profile::new_career`). `charsave_bolts_init` (`0x151AF8`): the character into `+0xBC0`, the count of its items (`bolt_char_item_count` `0x14D988`) into `+0x28C`, the index by id (`+0x288`, a pointer, allocated once) all −1, then a state per item in the outfit data's order (its id, flags 0) with the index pointing at it, the rest of the 0x20D states (0xFFFF, 0); then `charsave_outfit_defaults` (`0x151428`): each of the character's defaults (`bolt_char_defaults` `0x14DC50`, count `0x14DC40`) put on (`outfit_wear`); every worn state ORed with 0x26; then each item by its price (`+0x0E`, × 10 when positive): 0 owned (0x02), −1 owned and put on; if one was put on that way, every worn state ORed with 0x06 and every other cleared of 0x04. So a new career wears its defaults and the items priced −1 (Moby's "Sleekers", 133, and 166, 568); Mac's three "II" suits (60–62) go on and come off again through their links, leaving his default suit. `outfit_wear` changes only the worn bit (0x10), and its sibling loop reads each sibling's state as it reaches it.

**The trick assignments** (`bagt_defaults`, `0x1505C8`, called with the character and `+0xBE6`; read 2026-10-11, the switch checked against the disassembly; ported, `ssx3_save::trick_defaults`): the first 0x5A bytes (15 records of 6) cleared; bytes 0 and 1 of records 0–4 and 9 set by the character (cases 0–8, the rest the default case); then for each record k the words at `+2` and `+4` get the low n bits (n the u16 at `0x45AAE4` + k × 0x14), both less bits 0 and 1, the first also less bit (byte 1). What the bytes mean (the button and trick assigned) isn't read. `charsave_reset_relations` (`0x151A50`, read 2026-10-10; called with the record's character `+0xBC0`, which `charsave_bolts_init` has just set, and by `0x156880` with the index) sets each of the ten rivalries to the 3 bytes at `0x4A0B98` (1, 0, 0: neutral, level 0, **0 points**), then, by the table at `0x4402F8` (12 bytes per character, its only reader): the record for the word at `+4` (the friend) gets relation and level (0, 0), else the one for the word at `+8` (the rival) gets (3, 2); the points stay 0. The table: Moby (Mac, Psymon), Kaori (Mac, Elise), Allegra (Kaori, Moby), Mac (Zoe, **Mac**), Zoe (Moby, Viggo), Griff (Nate, Mac), Elise (Nate, Allegra), Nate (Griff, Viggo), Psymon (Zoe, Kaori), Viggo (Moby, Griff). Each record's first word (1, 2, 3, 0, 4, 5, …, 9) is read by nothing; read against it the table would be one record out of step, but the code indexes by the character, so Mac is his own rival (`ssx3_rider::rivals::FRIEND_RIVAL`).

`charsave_reset` in full (`0x151670`, re-read 2026-10-10; `chardb_load` resets all three banks at boot, `0x156828(bank, 1)`, the banks then clear): with its third argument set, `charsave_bolts_init(record, character)` (the character into `+0xBC0`, the outfits); `+0x000` = 1; the flags `+0x278` keep bits 20–63, bits 0–5 clear and 6–19 set, then the word `+0x27C` = 0x11 (bits 32 and 36); `+0x280` and `+0x284` (halfwords) 1, `+0x282`, `+0x286` 0; `+0xACC` 0; `+0xBA0` 24 bytes cleared; the 26 result records (0, 0xFF, 0…); the 23 event records cleared; each of the 88 challenge words `+0x118` its bits 0 and 4 from bytes `+0x1A`, `+0x1B` of the challenge's 36-byte record (`0x43EA10`), bit 1 set, bits 2 and 3 clear, the rest kept; the stats from `0x5302D9` + character × 15 (`chardb_load`: `0x440B00` + character × 7, each + 5; all 5 on the disc); money and earnings 0; the relations (above, by `+0xBC0`); `bagt_defaults`; `+0xBB8` 8 bytes, `+0xDE4` 0x54 bytes and the byte `+0xF04` cleared; 25 words at `+0xE38` + 8 × i cleared with bits 0–24 of `+0xF00`; 61 bits from `+0xF08`; `+0xF28` 4 bytes, `+0xF30` 0x50 bytes, `+0xF80` cleared. Ported as `ssx3_save::Profile::new_career` but for the outfits and the trick assignments.

**What the port reads of a profile** (`ssx3_save::Profile`, read 2026-10-10): the rivalries and the stats reach the race (`ssx3-game --save`); the rest has typed accessors, used by nothing yet: `career_new` (`+0x000`), `collectibles` (an event's 64-bit mask), `big_challenge`, `flags` (`+0x278`), `difficulty`, `outfit_items` (`charsave_bolts_init`: `+0x290` holds `+0x28C` states of an item id (u16, 0xFFFF none) and its flags (u16, 0x10 worn, 0x02 owned); the index at `+0x288` is a pointer the game rebuilds on load), `money` and `add_money` (`econ_add_money`), `events_done`, `result`, `peak_medals` (`+0xBA0`, as bytes), `best_levels`, `career_bests`, `milestones` (`+0xF28`), and `owns` for posters, cards, art, videos and figures (`reward_pick_unowned` `0x1570F0`, kinds 3–7: bit i % 8 of byte i / 8 from `+0xF30`, `+0xF36`, `+0xF45`, `+0xF52`, `+0xF53`). Not wired, and why: the money a race pays, the medals, the milestones and the unlocks all come from `score_event_finished` → `reward_event_result`, which run in World Circuit only; the other money, `trick_reward` (`0x119EF8` → `0x159820` → `reward_pay_prize`: a jump's, a combo's or a script's points ÷ 500, at most 20, from `trick_sequence_end`, `trick_combo_end` and `trick_add_points`, and the missions' and collectibles'), pays only with the set-up's kind 4 and mode 0 (World Circuit's free ride; checked in all three). The port races only Quick Play, which pays and records nothing in the profile (only the records and the rivalries change). Not read: the bit layout of the characters unlocked (`+0xF57`), the layout inside `+0xBA0`'s 8 bytes per peak, the event records' first byte (`+0x004` + event × 12), the word `+0x27C` as the last place (`0x146D98`) against the flags' high word, and how the front end shows money (the units, above).

## Results and medals (Score, id 8)

**A medal is 0 platinum, 1 gold, 2 silver, 3 bronze; 0xFF none.** `score_medal_for_place` (`0x155398`): first place gold, second silver, third bronze, else none. When an event is over (`score_event_finished`, `0x154F58`, from `0x238230` after the final heat): the place's medal; in a rival challenge gold for a win, else none. Only in World Circuit and outside free ride does the rest happen: **platinum replaces the medal when the run beats the platinum target** (a time at or under the target × 60 ticks in races and rival time challenges, a score at or over it elsewhere), then `reward_event_result` (below).

`score_submit` (`0x154B28`; read in full 2026-10-09): **each rider's run as it crosses the line.** `rider_finish` (`0x125108`) calls `rider_result_submit` (`0x238230`), which has the event's handler fill the rider's result (`0x536040`, its time in ticks for a race) and, unless the event's id is above 0x10 or a replay plays back (the replay's state, GameModule `+0x28`, 1–9), calls `score_submit(Score, rider, the rider's trick statistics, that result)`; for rider 0 it then checks the mountain-mastered milestone, and after the final heat `score_event_finished`. `score_submit` does nothing for a rider without a profile (`rider_profile` 2: the AI). For a human it copies the 0xAC bytes of run stats to `+0x20` + profile × 0xB0 (the word after them, `+0xCC`, = −1), runs `score_update_bests_wc` (`0x154AC8`: the career bests without a value, World Circuit only), clears `+0x10` + profile × 4 and sets **the profile's rank, `+0x18` + profile × 4, to −1**. In races and time challenges (the kind byte `0x52FFF8` 0 or 5) **the ticks become whole seconds**: the result taken unsigned to a float, × 0.016666668 (gp−0x6DEC, `0x49BC84`), truncated (`cvt.w.s`). If records are allowed (`score_records_allowed`, `0x155850`: a profile below 2 and `rules_any_set(0)` (`0x14F880`) false: the five words at `0x5302B8`–`0x5302D4` the race rules and cheats set, which the main menu and the rule screen clear) and the event's row exists (`records_row` of the event's id, the events table's `+0x00` with 0x16 read as 0, and the type `0x535612`), the run goes in at the first of the five records it equals or beats (races and time challenges: value ≤ record, else value ≥ record; compared unsigned, `sltu`): the records from there move down one (the fifth dropped) and it takes the value, the rider's character (`rider_character`) and the rider's slot name (`newplayer_name`, `0x147170(…, rider)`: the working slot's name at `0x5349E0` + rider × 0x1C, filled from `kT_MEMPlayerName` with rider + 1, "PLAYER 1", when empty; the live slots get the same from `newplayer_slot_reset`, `0x149A88`), copied; **the profile's rank becomes its place, 0–4**. With two humans (`0x5355FC` > 1) the other profile's rank, when at or below that place, moves down one, and past 4 becomes −1. Then the career bests (`score_update_bests` with the value as a time or a score), and in World Circuit the character's best for the event (`charsave_set_best`, `0x1524D0`) into `+0x10` + profile × 4. The Score interface (0x230 bytes, `0x1549B8`) starts with `+0x18` and `+0x1C` at −1 and nothing else writes them: the finish's `new_record` and the results' top times read them ([ui.md](ui.md)). Snow Jam's row (12) on the disc: 2:57 BOMBER, 3:05 TRICKY, 3:11 SIMON, 3:24 JAY, 3:35 BADBRAD, so a Quick Play run of 3:35 or under (whole seconds) enters it.

**The records table** (`0x535618`, from the defaults at `0x43F728`, 0xA28 bytes; saved in the global save): 26 rows of five records of 20 bytes, `+0x00` the value (whole seconds, or points), `+0x04` the character, `+0x08` the name (12 bytes). The row (`result_slot`, `0x14AB68(event, type)`): none (26) past event 16; the peak challenges' types 6–11 their own rows 0–5; else the event's two (type, row) pairs at `0x459EF8` + event × 0x10: events 0–4 type 0 rows 12–16, 5–7 type 1 rows 17–19, 8–10 type 3 rows 20–22, 11–13 type 2 rows 23–25, 14–16 types 4 and 5 rows 6–11 (each event's second pair (14, 26) otherwise). Read back by `score_record_value` (`0x1551A0`: the value, 0 with no row), `score_record_name` (`0x155278`: the name, gp−0x1EAC's empty string with no row) and `score_record_character_name` (`0x155200`: the character's first name in `charDB`, `0x530390` + character × 0x88), each for the current event (`0x52FFF0`, its index, which is also its id) and type. Ported: `ssx3_hud::records`, kept in the global save (`ssx3_save::Global`, `ssx3-game --save`).

**Result records** (`charsave_result`, `0x152408`; the slot from `result_slot`, `0x14AB68`): slots 0–5 the challenges (types 6–11), 6–11 the rival challenges at the three back-country events (time, points), 12–16 the races, 17–19 slope style, 20–22 big air, 23–25 half pipe. A record: `+0` played, `+1` the best medal, `+2` how many times gold or platinum, `+4` the best value. `charsave_set_medal` (`0x152598`) counts the medal and keeps the better one; the first medal of a race or trick event also counts toward its peak (`+0xBA0`). `score_best_medal` (`0x155968`) reads a rider's best medal, 0xFF outside World Circuit.

**The medal recorded** (read 2026-10-11; ported, `ssx3_save::Profile::set_medal`, `event_result`). `charsave_set_medal(record, event, type, medal)`: nothing for no medal (0xFF) or no record (`result_slot` 26); the record's `+0` = 1; gold or platinum (< 2) adds one to the u16 at `+2`; with a medal held, a better one (signed compare) replaces it (returns 1), else nothing (0); a first medal adds one to the peak's word, `+0xBA0` + peak × 8 for a race, `+0xBA4` + peak × 8 for types 1–3 (the peak the event record's `+0x54`, `0x43D5A4` + event × 100), and is kept. `reward_meets(held, medal)` (`0x156AD0`): no medal meets nothing, anything meets none held, else a smaller number. `econ_prize` (`0x1510B0`) outside the peak challenges looks the event up in the 17 records of 20 bytes at `0x4401A0` (event, then platinum, gold, silver, bronze ÷ 100; the last matching record wins) and returns the medal's × 100; the peak challenges (types 6–11) ask `newrace_challenge_prize` by medal tier (not read). `newrace_platinum_target(event, type)` (`0x1456A0`): none for types 6–11; events 0–13 the short at `0x440A82` + event × 4 (a race's in seconds, × 100 for the trick events); the back country (14 on) that short for type 4, `0x440A8E` + event × 4's × 100 for type 5, none for the rest. `score_event_finished(Score, rider, place, result)` (`0x154F58`): for a profile (< 2) the place at `+0xCC` + profile × 0xB0; the medal for the place (types 4 and 5: gold for first, else none); in World Circuit `0x1E2620(type, event, place)` (a PDA message, skimmed); with a medal, in World Circuit `0x1E1F00` and outside types 4–5 `0x1E1598` (messages, skimmed); then, in World Circuit outside free ride (kind byte `0x52FFF8` not 4), platinum when the target is met, and `reward_event_result(Reward, profile, character, type, event, medal)`. Of `reward_event_result` the first medal's milestone is granted only for gold or platinum when the record's `+2` (the gold count) is still 0; the held medal is read before the prize: not met, `charsave_set_medal` and half the prize (unsigned shift) paid; met, the path's state before, the full prize paid, the medal set, and the path's milestone when the path is now done.

**Career bests** (`score_update_bests`, `0x155490`, in World Circuit): ten values kept from the run stats, the event noted. Eight have levels (`score_best_level`, `0x155400`; three thresholds at `0x440AD0`), the highest kept in `+0xBB8`:

| Level slot | From the run stats | Thresholds |
|---|---|---|
| 0 | float `+0x58` | 2,500 / 12,000 / 30,000 |
| 1 | float `+0x5C` | 3 / 5 / 8 |
| 2 | float `+0x50` | 5 / 8 / 9 |
| 3 | `+0x2C` | 3 / 6 / 10 |
| 4 | `+0x20` | 5 / 8 / 10 |
| 5 | `+0x1C` | 5 / 8 / 10 |
| 6 | the best trick-event score ÷ 100 | 1,500 / 5,000 / 10,000 |
| 7 | `+0x88` | 10 / 20 / 100 |

The other two bests are the fastest race time and `+0x18`.

Read in full 2026-10-14 (ported: `ssx3_save::Profile::update_bests`, `Career::submit_bests`, from the finish's step in `ssx3-game`'s `ui/hud.rs`). Only in World Circuit (`0x52FFF9` 0) and for a profile below 3; the record is `0x4A66A8` + profile × 0x9B50 + character × 0xF88; the event noted is the event record's id (`0x43D550` + `0x52FFF0` × 100; 0x16 as 0). The ten slots at `+0xDE4` + i × 8 (value, event), each taken when the held value is at or below the new (signed `slt`): 0 knockdowns `+0x2C` (level 3), 1 Ubers `+0x18`, 2 the high-level Ubers `+0x1C` (level 5), 3 Uber grinds `+0x20` (level 4), 4 the best combo `+0x88` (level 7), 5 the longest stall `+0x5C`, 6 the longest rail `+0x58`, 7 the longest air `+0x50` (the floats + 0.5 truncated; levels 1, 0, 2); 8 the time (the 4th argument: above 0, the set-up's type `0x52FFFA` 0, and none held or at or under it); 9 the score (the 3rd: above 0, in types 1–3 or kind `0x52FFF8` 6; level 6 by score ÷ 100). In free ride (type 12) the loop starts at 8. Then `+0xE34` = the best combo when at or above it. `score_best_level` compares the full value with the shorts (3 at the third, else the highest of the first two met + 1, else 0) and keeps the larger at `+0xBB8` + slot (signed byte). `score_submit` runs `score_update_bests_wc` (`−1`, `−1`) first and then `score_update_bests` with its value as the time (kinds 0, 5: whole seconds) or the score. `charsave_set_best` (`0x1524D0`): with a result record and a value not 0, the record's `+4` takes it when 0 or beaten (lower in types 0, 4 and 6–8, higher in the others, unsigned); it returns 1 then, which `score_submit` keeps at the Score's `+0x10` + profile × 4.

**The run's statistics** (read 2026-10-11, in part). The block is the trick object's `+0xFC`–`+0x1A7` (0xAC bytes; cleared with `+0x18C` = −1 by `0x1175B8` as each rider is set up, `0x12B180`), copied by `score_submit`; FELoad's `100QPStat` shows seven of them ([gameflow.md](gameflow.md), *The loading screens*). By the block's offset (the trick object's less 0xFC):

| Block | Trick | What | Written by |
|---|---|---|---|
| `+0x00`, `+0x04` | `+0xFC`, `+0x100` | the spins' and flips' degrees: each scored sequence's `trick+0x34` and `+0x38` (rad; `trick_descriptor` has negated them in place for a switch start and a kind-4 rail) × 57.295776 (gp−0x79F0, `0x49B080`), truncated, to the nearest 180 (a remainder below −90 or above 90 away from zero, else dropped), made positive | `trick_sequence_end` |
| `+0x08` | `+0x104` | tricks ended with ids below 0x13 (`+0x4C`; 0x13–0x22 go to `+0x50`, not summed) | `trick_sequence_end` |
| `+0x0C` | `+0x108` | **handplants**: `trick_stall_end`'s `+0x80` | `trick_sequence_end` |
| `+0x14` | `+0x110` | sequences scored | `trick_sequence_end` |
| `+0x18` | `+0x114` | **Ubers**: each scored sequence's `+0x54` (`trick_end` for ids from 0x23; an Uber grind's end one more) | `trick_sequence_end` |
| `+0x1C` | `+0x118` | Ubers ended at a trick level of 6 or more (`+0x58`) | `trick_sequence_end` |
| `+0x20` | `+0x11C` | **Uber grinds**: `trick_uber_grind_end`'s `+0x74` (`0x119958`: `+0x54` and `+0x74` + 1, then `trick_sequence_end`) | `trick_sequence_end` |
| `+0x28` | `+0x124` | **wipeouts**: `trick_crash` (`0x119B08`) without a knocker | `trick_crash` |
| `+0x2C` | `+0x128` | **knockdowns**: riders this one punched into a crash (`trick_knockdown` `0x119400`, from `rivalry_punch_crash`) | `trick_knockdown` |
| `+0x30` | `+0x12C` | knocked down by a rider (`trick_crash` with one) | `trick_crash` |
| `+0x38` | `+0x134` | tricks in the combos paid (`+0x9C` added when it pays) | `trick_combo_end` |
| `+0x48` | `+0x144` | **seconds tricks were held**: each scored sequence's `+0x44` (`trick_end` adds each trick's `+0x40`, the time held; `trick_sequence_reset` clears it) | `trick_sequence_end` |
| `+0x50`–`+0x5C` | `+0x14C`–`+0x158` | the longest of a sequence's `+0x30`, `+0x48` (the longest trick held), `+0x24` (the rail's distance) and `+0x78` (the stall's time), kept as the larger | `trick_sequence_end` |
| `+0x70`… | `+0x16C` + rating × 4 | sequences by the rating (`0x119310`, 0–5) of their points so far | `trick_sequence_end` |
| `+0x88` | `+0x184` | **the best combo**: the most tricks in a combo paid | `trick_combo_end` (`0x117718`) |
| `+0x8C` | `+0x188` | the largest combo pot paid (taken when above) | `trick_combo_end` |
| `+0x90`, `+0x94` | `+0x18C`, `+0x190` | the best sequence's points so far (signed, −1 at the reset) and its 8-byte descriptor, taken when above: `trick_descriptor`'s buffer, cleared and filled whether or not it returns one | `trick_sequence_end` |
| `+0x9C`–`+0xA4` | `+0x198`–`+0x1A0` | the run's score; the bonuses; the points lost to crashes (each crash's sequence points so far, `trick_sequence_bank`'s return; ported 2026-10-20, `RunStats::crash_points`) | above, [tricks.md](tricks.md); `trick_crash` (`0x119B08`) |

`trick_sequence_end` adds to them only with points (`trick_points_so_far` > 0) and not once the race is over. `trick_end` (`0x1197D8`) counts a trick ended with an id below 0x13 in `+0x4C`, 0x13–0x22 in `+0x50`, from 0x23 an Uber in `+0x54` (and `+0x58` at a trick level of 6 or more). Ported (`ssx3_rider::trick::RunStats`, `Tricks::run_stats`): the seven `100QPStat` shows, and since 2026-10-14 the bests' (`+0x1C` from `trick_end`'s `+0x58`: an Uber ended at `Rider+0x2F4` 6 or more; `+0x50`–`+0x5C`; `trick_end`'s `+0x48`, the longest held) and the rest of the block but the crash losses (`+0x00`–`+0x08`, `+0x38`, `+0x70`–`+0x84`, `+0x8C`–`+0x94`: `Tricks::sequence_record`; `trick_stats_reset` `0x1175B8` as `Tricks::stats_reset`); `ssx3-game`'s `save.rs` keeps them as the player's finish submits them (`Career::run_stats`).

**At an event's entry from free ride** (`0x12B180`, read 2026-10-14; from `section_enter_event` before NewRace's kind and type change): for each of the riders' manager's riders (`+0x28`, count `+0x78`), `score_update_bests_wc(rider index, its trick object's +0xFC)` (`0x154AC8`: with the mode `0x52FFF9` 0 and the rider's profile below 2, `score_update_bests(rider, block, −1, −1)`), then `trick_stats_reset`. In free ride's type (12) `score_update_bests` starts at slot 8 and has no time or score, so only `+0xE34`, the best combo, can change. Ported: `ssx3_hud::flow::Event::RunBests`, taken before the state step (`ssx3-game`'s `ui/hud.rs`, `Career::update_bests_wc`).

## Money (Econ, id 11)

`econ_money` (`0x150998`) and `econ_earned` (`0x150A30`) read a character's money and lifetime earnings (`+0xAC4`, `+0xAC8`; the `_rider` forms `0x1509D0`, `0x150A68` go through the rider's profile and character). `econ_add_money` (`0x150B00`) adds to both, `econ_spend` (`0x150BB8`) takes from the money only.

**Prize money** (`econ_prize`, `0x1510B0`): by event and medal, from `0x4401A0` (× 100):

| Events | Platinum | Gold | Silver | Bronze |
|---|---|---|---|---|
| Snow Jam, R&B | 25,000 | 10,000 | 5,000 | 2,500 |
| Metro-City | 25,000 | 15,000 | 10,000 | 5,000 |
| Ruthless Ridge, Style Mile | 50,000 | 25,000 | 15,000 | 5,000 |
| Intimidator | 50,000 | 40,000 | 20,000 | 10,000 |
| Gravitude | 100,000 | 80,000 | 40,000 | 20,000 |
| Kick Doubt | 100,000 | 50,000 | 25,000 | 10,000 |
| Crow's Nest, The Junction | 25,000 | 7,500 | 5,000 | 2,500 |
| Launch Time, Schizophrenia | 50,000 | 20,000 | 10,000 | 5,000 |
| Much-2-Much, Perpendiculous | 100,000 | 40,000 | 20,000 | 10,000 |
| Happiness | 25,000 | 10,000 | 5,100 | 2,600 |
| Ruthless (back country) | 50,000 | 25,000 | 5,100 | 2,600 |
| The Throne | 100,000 | 50,000 | 5,100 | 2,600 |

A challenge pays its tier's prize (platinum and gold the gold one): Time Challenge 5,000 / 10,000 / 25,000 on peak 1, 20,000 / 40,000 / 75,000 on peak 2, 25,000 / 50,000 / 100,000 on peak 3; the points challenges the same. **A medal no better than the one already held pays half** (`reward_event_result`).

**Stats cost** (`econ_buy_stat`, `0x150C90`: the stat must be under 55 and the money enough; the point is bought and the stats reloaded): by the stat's current value ÷ 5 − 1 (`econ_stat_cost`, `0x150EC0`, table `0x440150`): 250 for 5–9, then 500, 750, 1,000, 1,250, 1,500, 1,750, 2,000, 2,500, and 5,000 for 50–54.

**Outfit items** cost their price field × 10 (the item's short `+0x0E`; `bolt_unlock`, `0x14B560`, spends it when buying, and also gives every item whose price is minus the bought item's id). Rewards and characters cost their record's price × 10 (below). `0x151220` maps a medal to 2,000, 4,000 or 6,000 (not traced).

## The career: paths, milestones, rewards (Reward, id 13)

**The rewards file** (`DATA/BE/RWRDPS2.DAT`; its layout is in [docs/formats/rewards.md](../formats/rewards.md)): loaded by `rewards_load` (`0x15ADC8`), parsed by `rewards_parse` (`0x15A888`) into `0x4C3898`, looked up by `rewards_table` (`0x15A4E8`).

**Each peak has four paths**: race (0), freestyle (1), explore (2), earnings (3) (`reward_path_done`, `0x157C60`). The race and freestyle paths list events (`0x45A6F8`, pairs of type and event); the path is done when the character has any medal in each:

| Peak | Race path | Freestyle path |
|---|---|---|
| 1 | Snow Jam, Metro-City, rival time at Happiness, Time Chall. Peak 1 | R&B, Crow's Nest, The Junction, rival points at Happiness, Points Chall. Peak 1 |
| 2 | Ruthless Ridge, Intimidator, rival time at Ruthless, Time Chall. Peak 2 | Launch Time, Schizophrenia, Style Mile, rival points at Ruthless, Points Chall. Peak 2 |
| 3 | Gravitude, rival time at The Throne, Time Chall. Peak 3 | Much-2-Much, Perpendiculous, Kick Doubt, rival points at The Throne, Points Chall. Peak 3 |

The explore path needs a tier in both counts (index 0 the best, 3 the lowest): the collectibles found on the peak (`mission_collectibles`, `0x153778`: the bits set in the peak's events' masks) against 155/100/70/40 on peak 1, 148/100/80/60 on peak 2, 122/90/80/70 on peak 3 (`reward_collectible_tier`, `0x158A20`); and the big challenges done (`mission_big_challenges`, `0x154540`; 88 in the table at `0x43EA10`: 40 on peak 1, 27 on 2, 21 on 3) against 40/32/22/12, 27/24/18/12, 21/18/16/12 (`reward_challenge_tier`, `0x158AC0`). The earnings path needs lifetime earnings of 100,000, 250,000 and 1,000,000 for peaks 1–3 (`reward_earnings_tier`, `0x158B60`).

A peak is **conquered** when its four paths are done (`reward_peak_conquered`, `0x157AE8`), **mastered** when every race and trick event on its paths has gold or platinum, every challenge on them a medal, and both explore counts the top tier (`reward_peak_mastered`, `0x157990`). The mountain is mastered when all three peaks are and all eight career-best levels are 3 (`reward_mountain_mastered`, `0x157850`).

**Milestones** (`reward_grant_milestone`, `0x159D40`): 32, each granted once per character (bits at `+0xF28`, `0x15A350`/`0x15A3C8`), each logged for the results screen (`0x15A698` into `0x4C38F0`). After granting one it checks the cascade: mountain mastered → 0, all peaks conquered → 1, peak k conquered → 2 + k, each path done → its milestone.

| Milestone | When | Grants |
|---|---|---|
| 0 | the mountain mastered | Far East Myth (character 29) |
| 1 | all three peaks conquered | Gutless (24) |
| 2, 3, 4 | peak 1, 2, 3 conquered | Jurgen (18), Snowballs (25), NW Legend (26) |
| 5, 8, 11, 14 | peak 1's race, freestyle, explore, earnings path | four cards and a poster; **the Peak 2 pass** |
| 6, 9, 12, 15 | the same on peak 2 | a figure and two pieces of art; **the Peak 3 pass** |
| 7, 10, 13, 16 | the same on peak 3 | Unknown Rider (27), Churchill (23), Canhuck (28), Cudmore (21) |
| 17–19 | first gold in a race or trick event on peak 1–3 | a random outfit item flagged for that peak |
| 20–31 | first gold in a rival time, rival points, time or points challenge, by peak | a random bonus outfit item |

The cards, posters, art and figures are picked at random among those not owned (`reward_pick_unowned`, `0x1570F0`). Owning all of a kind unlocks a character: all cards Hiro (17), all figures Svelte Luther (19), all posters Stretch (20), all art Bunny San (22). Brodi, JP and Marisol (10, 12, 14; peak 1) cost 20,000; Eddie, Luther, Marty and Seeiah (11, 13, 15, 16; peak 2) cost 40,000. Outfit items come from `reward_pick_peak_bolt` (`0x156CE0`; item flag `+0x34` bit 0x100, 0x200 or 0x400 by peak) and `reward_pick_bonus_bolt` (`0x156F50`; bit 0x800), given by `bolt_unlock`.

**An event's result** (`reward_event_result`, `0x159258`): it finds the event's path and peak (`reward_path_of_event` `0x15A428`, `reward_event_peak` `0x15A408`; a challenge's peak from its type) and its prize. A first gold or platinum grants the event's milestone (17–31). A medal no better than the held one is recorded and pays half. A better one pays in full, is recorded, and grants the path's milestone when that makes the path done. Then the mastery check, the paid prize and medal kept at the interface's `+0x10` and `+0x14`, and the notice flags (`+0x278`) for the front end. Prize money goes through `reward_pay_prize` (`0x159888`): it adds to a session total and the character's money, and when lifetime earnings cross the next goal (gp `0x4A0BE0`, `reward_next_earnings_goal` `0x158C50`) grants the earnings paths now done.

**Ported** (2026-10-11, re-read in the decompile: `ssx3_save::rewards`; `ssx3-game`'s `Career::event_finished`, `event_start`): `reward_event_result` in full (the details below), `reward_grant_milestone` with its picks (2026-10-11: milestones 5, 8, 11, 14 four cards and a poster, 6, 9, 12, 15 a figure and two pieces of art, each `reward_pick_unowned` (`0x1570F0`: `rand_clock` % (the kind's count, `reward_kind_total` `0x157280` from the rewards file, − those owned, `reward_kind_owned` `0x157588`), that many unowned bits on) and `reward_grant_card`/`poster`/`figure`/`art` (the bit; the kind all owned unlocks its character), logged as kinds 4, 3, 7, 5; 17–19 `reward_pick_peak_bolt` (`0x156CE0`: of the character's items flagged 0x100, 0x200, 0x400 by peak and not owned, by `rand_clock`), 20–31 `reward_pick_bonus_bolt` (`0x156F50`, flag 0x800), given by `bolt_unlock` (`0x14B560`: `charsave_set_item_owned`, and every item priced at the id negated), logged as kind 9; the picks come after the messages and before the passes), `reward_grant_passes` (with 1 the flags' bit 12, the peak 2 pass; with 2 bit 13 then bit 12; each logged as kind 2 with the character × 3 + 2 or + 1), `reward_unlock_character` without paying (bit character − 10 from `+0xF57`, the owned bits' layout), `reward_path_done`, `reward_peak_conquered`, `reward_all_conquered`, `reward_peak_mastered`, `reward_mountain_mastered` (the eight career-best levels of profile 0's record of rider 0's character, `score_best_level_of` `0x155320`, summing past 23), the tiers (`0x45AC08`, `0x45AC38`: the first threshold the count reaches, −1 below all), `mission_collectibles` and `mission_big_challenges` out of a race, `reward_pay_prize`, `reward_next_earnings_goal`, `reward_event_start` (`0x158EA0`, from state 10's enter: the log `0x4C38F0` cleared, `0x15A580`; the earnings goal gp−0x1E90 the player's next; `0x158CF0` and `0x158DC8`'s explore goals into `0x440B48`, `0x440B58`; the Reward interface's `+0x14` −1 and `+0x10` 0). Details the summaries above leave out: **milestones 17–19 are granted every time** (`reward_grant_milestone` checks the bit only outside 17–19), so a peak's race or trick event gold with the record's gold count at 0 gives an outfit item each time; **the earnings goal is 0 until an event starts**, and with 0 `reward_pay_prize` only adds the money; the path table at `0x45A6F8` (per peak 0x28 bytes, per path 10: five (type, event) pairs, a negative type ending) gives the explore path two placeholder pairs ((0, 0), (1, 0)), each asking the tiers again in `reward_peak_mastered`, and the earnings path none; `reward_path_of_event` matches a peak challenge (types 6–11) by its type alone, the first list holding it (the race path for time, the freestyle path for points). **The notices** at the end of `reward_event_result`, with a medal: the path's list walked in order; a rival challenge (types 4, 5) without a medal ends it with the peak challenge's notice kept; any other entry without one ends it, and, before any rival challenge, keeps both notices; a list run to its end (type −1, a PDA message) or ended after the rival challenge clears the rival challenge's notice (race path bits 6, 7, 8 by peak, the freestyle path 9, 10, 11; then `0x1E23B8`), and a rival challenge with a medal also the peak challenge's (14–16, 17–19). These are the flags that shut the challenges on the transport map (`map_event_shut`).

Picking up a collectible or finishing a big challenge (`reward_collectible_found` `0x159A10`, `reward_challenge_done` `0x159B78`, called from the riding area at `0x10F338`, `0x10F2D8`) recounts the peak against the next tier and grants the explore path and the mastery when due.

## Rivalries (Aggression, id 12)

A character's record for each other character (3 bytes at `+0xBC1` + other × 3): the relation (0 friend, 1 neutral, 2, 3 rival), the aggression level (read by `ai_aggression`, [rivals.md](rivals.md)) and points. `aggression_tally` (`0x155C60`, on each knock between riders) adds 1, 2, 4 or 6 points by the knock's kind; the level is points ÷ 5. When it rises (with a notice for the player in World Circuit), the relation caps it: a friend at 2 (10 points); a neutral rider past 3 becomes a rival at level 2 (10 points); relation 2 between 1 and 3; a rival between 1 and 4. `aggression_decay` (`0x155EC8`) takes 3 points from every record of every rider in the race, with the same caps; a rival that falls to level 0 turns neutral at level 3.

## Skimmed

- **Outfits** (Bolt, `0x14ABE0`–`0x14DC50`): the bolt manager (`0x4A6150`; `0x14BDB8` returns it, `0x14C6A0` builds it, `bolt_load` and the item tables in [rider.md](rider.md)); items for a character (`0x14D988` count, `0x14D998` list, `0x14D448` index by id); the character save's item states (`0x14AC30`–`0x14B478`); the in-game outfit list (`0x14C7A0`, tag `Game Bolts`); the characters' icon files (`0x14B700`).
- **Trick assignments** (BAGT, `0x14F970`–`0x1505C8`): the working copy `0x5308C0` [3][10][0x1FE], committed by `bagt_commit` (`0x14F9D0`); the grab Uber lookups in [tricks.md](tricks.md).
- **Saves** (`0x1526A8`–`0x1530C0`; the layouts read 2026-10-10, [gameflow.md](gameflow.md) *The files*): a profile save (`save_profile_build`, `0x1529C0`; `save_profile_load`, `0x152E50`) is the slot's name, the profile's 0x9B50 bytes, the slot's byte `+0x11`, and a checksum (`crc16_arc` `0x3E5EB8`, seed 0xFBEA) over the rest; the global save (`save_settings_build` `0x1527C8`, `save_global_load` `0x152C20`) holds the options block (`0x535298`, 0x288 bytes), the records (0xA28 bytes) and the six slots' flags, checked the same way. Bank 2 (the AI's, the other console's player) is never saved: it starts from a new career at each boot. Ported: `ssx3_save`.
- **Options** (`0x14F250`–`0x14F908`): bit fields in `0x535010`; probably the language (`0x14DE28` calls `0x149A88`, which uses `kT_MEMPlayerName`, and `0x14FCB0`; the default names are `PLAYER %d`, `JOUEUR %d`, `SPIELER %d`).
- **Network** (`0x14E0E0`–`0x14ECA0`): packs the race setup, slots and the characters' saves for the other console (`0x534530`, `0x534A88`) and unpacks them into the third bank.
- **Missions** (`0x153310`–`0x154908`): counts and flags for collectibles and big challenges; in a race the counts are live (`0x153630`, `0x154450`).

## Open questions

- The units: prize money × 100, prices × 10 and stat costs as stored are all one currency in the code; how the front end displays it is not read.
- The run stats block (*The run's statistics*): `+0x10`, `+0x24`, `+0x34`, `+0x3C`–`+0x44`, `+0x60`–`+0x6C`, `+0x98` (their writers not followed).
- `0x238230` checks milestone 0 with the profile passed as the character (`reward_milestone_granted(…, profile, profile, 0)`); a bug in the game, to keep or note in the port.
- The pairs table at `0x530000`, the event field `+0x60`, the slot byte `+0x12`, and the event fallback at gp−0x1F34 in `newrace_event_time`.
- Mode 2's role (both 0 and 2 carry the tag `BEPreRace`).

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x14DC80` | `be_library` | read | The library singleton; the first call initialises. |
| `0x149860` | `be_library_init` | read | `chardb_load`, the default records, the fourteen interfaces. |
| `0x14DD58` | `be_interface` | read | `(library, id)`: the current mode's interface `id`. |
| `0x1565E0`, `0x1530F8`, `0x1563A8` | `be_mode0_new`, `be_mode1_race_new`, `be_mode2_new` | read | The three modes. |
| `0x156638`, `0x153150`, `0x156400` | `be_mode0_interface`, `be_mode1_interface`, `be_mode2_interface` | read | A mode's `+0x0C`: the interface by id. |
| `0x156758`, `0x1567C0`, `0x153270`, `0x1532C8`, `0x156520`, `0x156580` | — | read | The modes' `+0x1C` and `+0x24`: clear and set the interfaces' editable flags. |
| `0x14DE68` | `be_set_mode` | read | Leaves the current mode, enters another. |
| `0x14DF08`, `0x14DFA8` | `be_save`, `be_load` | read, skim | The mode and each interface to and from a stream. |
| `0x14DD98`, `0x14DE28`, `0x14DEE8`, `0x14E048`, `0x14E050`, `0x14E0C0` | — | skim | Library wrappers: destroy, language, network packing. |
| `0x1448D8`, `0x145970`, `0x14EDD8`, `0x147F78`, `0x14F250`, `0x1526A8`, `0x14F970`, `0x14E0E0`, `0x1549B8`, `0x14ABE0`, `0x153310`, `0x150948`, `0x155AC0`, `0x156A30` | `newrace_int`, `newplayer_int`, —, `stats_int`, —, —, —, —, —, —, —, `econ_int`, —, `reward_int` | read | The interfaces' singletons (table above). |
| `0x15BB70`, `0x15BB78`, `0x15BB80`, `0x15BB88`, `0x154A50`, `0x1553F0`, `0x1553F8`, `0x155B10`, `0x155B18` | — | read | Interface methods that do nothing (the defaults; Score's and Aggression's own). |
| `0x144928`, `0x1449E8` | — | read, skim | NewRace commit, revert. |
| `0x144AA8`, `0x144AF8`, `0x144D98` | `newrace_set_humans`, `newrace_set_extra`, `newrace_set_ai` | read | The rider counts (`set_humans` also resets the order). |
| `0x144DF0`, `0x145108`, `0x1451E8` | `newrace_set_kind`, `newrace_set_mode`, `newrace_set_type` | read | Above. |
| `0x144BC0`, `0x144BE0`, `0x144BF0`, `0x144C10` | `newrace_event_record`, `newrace_event`, — | read | The current event's record, index, name, short name. |
| `0x144C30`, `0x144C48`, `0x144C60`, `0x144C78`, `0x144C98`, `0x144CC0`, `0x144D18` | `newrace_event_peak` (`0x144C78`), `newrace_current_peak` (`0x144C98`) | read | An event's world, code, name, peak, the current event's peak, station flag, `+0x60`. |
| `0x144CE0` | `event_by_order` | read | The event with a given order (22 if none). |
| `0x144D38`, `0x144D50` | — | read | An area's name and type. |
| `0x144D70` | — | read | Puts a slot at a position (both arrays). |
| `0x144B20` | — | read | Copies the current event's names out. |
| `0x145340`, `0x145360`, `0x145378`, `0x145398`, `0x1453B8` | — | read | Names: the current event type, a type, the mode, the kind, a kind. |
| `0x1453D0` | `newrace_ai_score` | read | An AI rider's score for a heat. |
| `0x1454F8` | `newrace_event_time` | read | The run's time limit. |
| `0x1455D0`, `0x145600`, `0x145630`, `0x145668` | `newrace_challenge_target`, `_limit`, `_prize`, `_split` | read | The challenge table. |
| `0x1456A0` | `newrace_platinum_target` | read | The platinum target. |
| `0x145870`, `0x1458C8` | `newrace_type_of_event`, — | read | Event to type, type to kind. |
| `0x145750` | `location_rival` | read | [rivals.md](rivals.md). |
| `0x145930` | — | read | NewPlayer's base: vtable, `0x145B20`, `newplayer_init`. |
| `0x1459B8`, `0x145A98`, `0x145B20` | `newplayer_commit`, —, `newplayer_revert` | read | Slots: commit (or the restricted commit), revert. |
| `0x145BD8` | `newplayer_init` | read | Default slots, then revert. |
| `0x146E98` | `newplayer_nth_used_slot` | read | First or second slot with a profile. |
| `0x1472C8`, `0x147318`, `0x147338`, `0x147398`, `0x1473D0`, `0x147410`, `0x147448`, `0x147488`, `0x1474A8`, `0x1474C8`, `0x1474E8`, `0x1477B0` | `newplayer_character` (`0x147398`), `newplayer_slot_character` (`0x147488`) | read | Slot fields (above). |
| `0x147798` | `newrace_slot_at` | read | The live order. |
| `0x1477E8` | `player_slot_is_computer` | read | Flag bit 2. |
| `0x147C40`, `0x147CB8`, `0x147D20`, `0x147E18` | `newplayer_set_difficulty`, `newplayer_difficulty`, `newplayer_difficulty_up`, `newplayer_difficulty_down` | read | The drifting difficulty. |
| `0x145C38`–`0x146E10` (18), `0x146F40`, `0x146F88`, `0x147138`, `0x147220`, `0x147290`, `0x147528`–`0x147758` (9), `0x147828`, `0x147898`, `0x147908`–`0x147BB0` (5), `0x147F10` | — | skim | Slot and character-save accessors; default names (`0x146F88`, `PLAYER %d`); free ride's computer slot (`0x147828`, `0x147898`). |
| `0x147FD8`, `0x148098` | —, `stats_load` | read | Stats commit, revert. |
| `0x1494C0`, `0x1493D8`, `0x149690`, `0x148D80`, `0x148E68`, `0x1495A8`, `0x148F50`, `0x149038`, `0x149120`, `0x149208`, `0x1492F0` | `rider_stat_speed`, `rider_stat_1`, `rider_stat_tricks`, `rider_stat_edging_brake`, `rider_stat_3`, `stats_level_4`, `rider_stat_toughness_mass`, `rider_stat_toughness_punch`, `rider_stat_stability_land`, `rider_stat_stability_rail`, `rider_stat_stability_unused` | read, ported | A rider's stat as level ÷ maximum; 0.5 for a computer slot (above; `ssx3_rider::stats`). |
| `0x148950` | `stats_average_level` | read, ported | Mean level of the seven (`Stats::average_level`). |
| `0x149778` | `stats_landing_cheers` | read | [rails.md](rails.md). |
| `0x1483A0`–`0x1488F0` (14), `0x148B78`–`0x148D58` (7), `0x148158`, `0x148328` | — | skim | Per-stat set and get by rider (the setters called only by `stats_set_all`); pairs of stats; `0x148158` a profile record's stat k. |
| `0x148AA8` | `stats_set_all` | read | All seven of a rider's stats to level × 5. |
| `0x149BB8` | `chardb_load` | read | Above. |
| `0x14A080`, `0x14A0E0` | `rider_character`, `rider_profile` | read | [physics.md](physics.md). |
| `0x14A0B0` | `rider_override` | read | The rider's slot's override character (the live slot record's byte 2, `0x535530` + slot × 0x1C; slot by `0x52FFB0`[rider]); 0 none. |
| `0x14AC30`, `0x14AC50`, `0x14AD50`, `0x14AD28` | —, —, `rider_charsave`, `charsave_record` | read | Wrappers of `rider_character` and `rider_profile`; the rider's character record; `0x4A66A8` + bank × 0x9B50 + character × 0xF88. |
| `0x14B988` | `bolt_texture_name` | read | An item's texture file with its `$$$` filled from the other worn items of its texture kind ([../formats/rider.md](../formats/rider.md) §8); 0 for none. Ported, `Bolt::texture_name`. |
| `0x14D988`, `0x14D998`, `0x14DC40`, `0x14DC50` | `bolt_char_item_count`, `bolt_char_items`, `bolt_char_default_count`, `bolt_char_defaults` | read | A character's items (manager `+0x2C` count, `+0xA4` first index into `+4`) and default records (`+0x3EC` count, `+0x464` first into `+0x10`). || `0x1499A8`, `0x14A078`, `0x14A0B0`, `0x14A130`, `0x14A188`, `0x14A5E0` | — | skim | Library helpers: destroy, a rider's class, a rider's peak, network packing. |
| `0x147170`, `0x149A88` | `newplayer_name`, `newplayer_slot_reset` | read | A rider's slot name (*Results and medals*); a live slot cleared (flag bit 1, character 4, its name `kT_MEMPlayerName` with slot + 1), its character saves reset and three interfaces' resets. |
| `0x14F880` | `rules_any_set` | read | Any of the words at `0x5302B8` + 12 × n, `0x5302BC`, `0x5302C0` (n 0 here), `0x5302D0`, `0x5302D4` set: the race rules and cheats (*Results and medals*). |
| `0x14F818`, `0x14F858`, `0x14F8E0` | `rules_player_start_delay`, `rules_ai_start_delay`, `rules_head_start_most` | read | The start delay (`Rider+0xB30`, whole seconds): the largest of the rules' Head Start (`0x5302D4`) and the two players' `+8` (`0x5302C0`, `0x5302CC`), less the player's own `+8` or, for an AI rider, less the Head Start ([frontend.md](frontend.md), *What the race reads of the rules*; `ssx3_rider::rules`). |
| `0x14AB68`, `0x14AB20` | `result_slot`, `records_row` | read | An event and type's result slot (26 if none); its records table. |
| `0x14B560` | `bolt_unlock` | read | Gives an item (and its bundle), paying if asked. |
| `0x14BE70`, `0x14C068`, `0x14DB40` | `bolt_load`, `bolt_index_children`, `bolt_links_for` | read | [rider.md](rider.md). |
| `0x14AC30`–`0x14B478` (18), `0x14B700`–`0x14BD98` (8), `0x14BDB8`, `0x14C2B0`–`0x14C6A0` (10), `0x14C7A0`, `0x14D068`, `0x14D240`, `0x14D448`–`0x14D9D0` (9), `0x14DAA0`, `0x14DAC0`, `0x14DC00`–`0x14DC50` (4) | — | skim | The bolt manager and outfit states (above). |
| `0x14E130`, `0x14E1F8`, `0x14E2C0`, `0x14E2C8`, `0x14E5C8`, `0x14E9C0`–`0x14ECA0` (8) | — | skim | Network: commit, revert, pack, unpack. |
| `0x14EE28`–`0x14F210` (13) | — | skim | charDB fields for a rider; `0x14EF30` `character_weight`, `0x14EF70` the stance ([rider.md](rider.md)). |
| `0x14EEC8` | `char_first_name` | read (2026-10-11), ported (`ssx3_hud::overlay::first_name`) | `(iface, character, override)`: an override of 10–29 its own name from the table at `0x43F638` + override × 8 (eight bytes each: Brodi, Eddie, JP, Luther, Marisol, Marty, Seeiah, Hiro, Jurgen, Luther, Stretch, Cudmore, Bun San, Churchl, Gutless, Snowbal, Legend, ? Rider, Canhuck, Myth), else charDB's first name. The standings (`ov_standings_setup`) and the screen before the race (`ov_prerace_setup`) pass the seat's character and override (`+0x18`, `+0x40`). |
| `0x14EFA8` | `rider_size` | read | A rider's size (the model's scale, `rider_setup`; ported, `Board::size`, an override's by `ssx3_rider::board::override_size`, the player's override left out in World Circuit (the set-up's mode 0, slot 0)): by its slot's outfit kind (`rider_override` `0x14A0B0`: the slot record's byte 2 at `0x535530` + slot × 0x1C, byte 1 the character): 10 → 0.98, 11 and 14 → 0.85, 13, 18, 19, 21 → 1.0, 15 and 17 → 0.75, 20 → 1.2, 22 and 23 → 1.3, 26 → 1.5, 28 → 0.7, 29 → 2.0, any other → 0.9; with kind 0 (or the player in World Circuit), 0.8 when `player_slot_is_computer` says so, else the character table's `+0x48` × 0.01 (Moby 94, Kaori 80, Allegra 83, Mac 85, Zoe 85, Griff 70, Elise 96, Nate 100, Psymon 92, Viggo 89). Read from a race (trace 6): every rider had its character's size, the AI riders too, but for the AI Zoe in outfit kind 13 (1.0). |
| `0x14F2A8`, `0x14F360`, `0x14F418`–`0x14F908` (14) | — | skim | Options: commit, revert, bit fields, language. |
| `0x14F9D0`, `0x14FB40`, `0x14FCB0` | `bagt_commit`, — | read, skim | Trick assignments: commit, revert, reload. |
| `0x1505C8` | `bagt_defaults` | read | A character's default trick assignments. |
| `0x14FDF0`–`0x1505B0` (17) | — | skim | Trick table lookups; the grab Uber ones in [tricks.md](tricks.md). |
| `0x150998`, `0x1509D0`, `0x150A30`, `0x150A68` | `econ_money`, `econ_rider_money`, `econ_earned`, `econ_rider_earned` | read | Above. |
| `0x150B00`, `0x150B50`, `0x150BB8`, `0x150BF8` | `econ_add_money`, `econ_rider_add_money`, `econ_spend`, `econ_set_flag` | read | Above; the flag sets `+0x278` bit 12 or 13. |
| `0x150C90`, `0x150EC0` | `econ_buy_stat`, `econ_stat_cost` | read | Above. |
| `0x1510B0`, `0x151220` | `econ_prize`, — | read | Prize money; a medal's 2,000/4,000/6,000. |
| `0x151670`, `0x151A50`, `0x151AF8`, `0x151428` | `charsave_reset`, `charsave_reset_relations`, `charsave_bolts_init`, `charsave_outfit_defaults` | read | A new career for a character. |
| `0x151D00`, `0x151F60` | `outfit_wear`, `outfit_run_links` | read | [rider.md](rider.md). |
| `0x1511E8`, `0x1513D8`, `0x151628`, `0x151CB8`, `0x152158`, `0x152260`, `0x1523D8` | — | skim | Outfit state helpers (`0x151CB8` marks an item owned). |
| `0x152408`, `0x1524D0`, `0x152598` | `charsave_result`, `charsave_set_best`, `charsave_set_medal` | read | Result records. |
| `0x152458`, `0x1524A0` | — | skim | Result record fields. |
| `0x1529C0`, `0x152C20`, `0x152E50`, `0x1527C8` | `save_profile_build`, `save_global_load`, `save_profile_load`, `save_settings_build` | read | Above and [gameflow.md](gameflow.md); ported, `ssx3_save`. |
| `0x1526F8`, `0x152740`, `0x152770`, `0x152798`, `0x1530C0` | — | skim | Save buffers (`save file buffer`); `0x1529B8` and `0x152C18` give the sizes, 0xCCC and 0x9B61 (read). The global save, a profile's load. |
| `0x153778`, `0x154540` | `mission_collectibles`, `mission_big_challenges` | read | Counts per peak. |
| `0x1533C0`–`0x154450` (34, less `0x153778`), `0x1545F8`–`0x154850` (9), `0x154858`, `0x154908` | — | skim | Missions: flags, counts, save and load. |
| `0x154B28`, `0x154F58` | `score_submit`, `score_event_finished` | read | Above. `score_submit`'s records ported: `ssx3_hud::records::Records::submit`. |
| `0x154AC8`, `0x155850`, `0x1551A0`, `0x155200`, `0x155278` | `score_update_bests_wc`, `score_records_allowed`, `score_record_value`, `score_record_character_name`, `score_record_name` | read | *Results and medals*; the last four ported in `ssx3_hud::records`. |
| `0x155398`, `0x155400`, `0x155490`, `0x155320` | `score_medal_for_place`, `score_best_level`, `score_update_bests`, `score_best_level_of` | read | Above. |
| `0x155968` | `score_best_medal` | read | A rider's best medal for an event. |
| `0x154A18`, `0x154A58`, `0x155158`, `0x1552F8`, `0x1558B8`, `0x155A18` | — | skim | Score accessors: run stats, career bests (`0x1552F8`). |
| `0x1552E0` | `score_run_stats` | read | `(Score, slot)`: the slot's run statistics, `Score + 0x20 + slot × 0xB0`. || `0x155BC0` | `ai_aggression` | read | [rivals.md](rivals.md). |
| `0x155C60`, `0x155EC8` | `aggression_tally`, `aggression_decay` | read | Above. |
| `0x155B20`, `0x156110`, `0x156220`, `0x156328` | — | skim | A rivalry's relation; save, load. |
| `0x156828`, `0x156880`, `0x1568C8`, `0x1569C0`, `0x1569F8` | — | skim | Reset a bank's characters (`charsave_reset`), their rivalries; bit helpers. |
| `0x15ADC8`, `0x15A888`, `0x15A4E8` | `rewards_load`, `rewards_parse`, `rewards_table` | read | The rewards file. |
| `0x156A80`, `0x156AA8` | — | read | Start loading it; whether it is loaded. |
| `0x156AD0` | `reward_meets` | read | `(need, have)`: no result fails; any result meets "any"; else a better medal. |
| `0x156B00`, `0x156B50`, `0x156B98` | — | read | A trophy, medal, pass record. |
| `0x159D40` | `reward_grant_milestone` | read | Above. |
| `0x157C60`, `0x157AE8`, `0x157910`, `0x157990`, `0x157850` | `reward_path_done`, `reward_peak_conquered`, `reward_all_conquered`, `reward_peak_mastered`, `reward_mountain_mastered` | read | Above. |
| `0x158A20`, `0x158AC0`, `0x158B60`, `0x158C50` | `reward_collectible_tier`, `reward_challenge_tier`, `reward_earnings_tier`, `reward_next_earnings_goal` | read | Above. |
| `0x158980` | `reward_medal` | read | A character's medal for (type, event). |
| `0x159258`, `0x159888` | `reward_event_result`, `reward_pay_prize` | read | Above. |
| `0x158EA0` | `reward_event_start` | read, ported | State 10's: the log cleared, the earnings goal, the Reward interface's medal and prize reset. |
| `0x145DD0`, `0x1524A0` | `player_event_mark`, `charsave_set_event_done` | read, ported | An event's bit of `+0xACC` set (the first's argument 0) or cleared; from state 10's leave in World Circuit ([frontend.md](frontend.md), *The peaks' popup*). |
| `0x1590F0`, `0x1591E0` | `reward_path_milestone`, `reward_grant_path` | read | A path's milestone (5 + peak + 3 × path); grant it once. |
| `0x15A350`, `0x15A390`, `0x15A3C8` | `reward_milestone_granted`, — | read | Milestone bits. |
| `0x15A408`, `0x15A428` | `reward_event_peak`, `reward_path_of_event` | read | An event's peak; the path holding (type, event). |
| `0x1570F0`, `0x156CE0`, `0x156F50` | `reward_pick_unowned`, `reward_pick_peak_bolt`, `reward_pick_bonus_bolt` | read | Random rewards not owned. |
| `0x158688` | `reward_unlock_character` | read | A character's bit; pays if asked. |
| `0x158040`, `0x158168`, `0x158290`, `0x1583B8` | `reward_grant_poster`, `_card`, `_art`, `_figure` | read (poster), skim | Own one (pay if asked); all owned unlocks a character. |
| `0x158FD0` | `reward_grant_passes` | read | The peak 2 and 3 passes. |
| `0x159A10`, `0x159B78` | `reward_collectible_found`, `reward_challenge_done` | read, skim | Explore-path checks from the riding area. |
| `0x156BE0`–`0x156CC0` (8), `0x157280`–`0x157810` (19), `0x157B78`, `0x157BE0`, `0x157DD0`–`0x157F50` (6), `0x157F90`, `0x1584E0`, `0x1585C8`, `0x158770`–`0x158920` (10), `0x1589D0`, `0x158CF0`–`0x158FA0` (5), `0x159820`, `0x159CD8`, `0x15A4F8`–`0x15A7E8` (9), `0x15A840`, `0x15AE70`–`0x15B098` (5), `0x15BB90`–`0x15BDA0` (8) | — | skim | Reward accessors: counts and owned counts per kind, buying (`0x157F90`: a reward of any kind, [frontend-online.md](frontend-online.md)), the results log, the rewards file's front-end loading; `0x15B098` (2,776 bytes) not read. |
| `0x140680`–`0x140CF0` (27, less `0x140738`) | — | skim | Riding tail: small methods taken by 34–37 vtables, and their neighbours. |
| `0x140738`, `0x141480` | — | skim | Riding tail: called by `rider_construct` and `rider_machine_construct`. |
| `0x140D80`–`0x1428F0` (20), `0x142A50` | — | skim | Riding tail: destructors of the rider's effect objects (multiple inheritance); `0x142A50` destroys the set. |
| `0x144068`, `0x1441A0`, `0x1441B8`, `0x144610`, `0x144630` | — | skim | Riding tail; `0x1441B8` from the riders' tick and `slides_near`. |
| `0x144368` | — | read | Octree box query ([scripts.md](scripts.md)). |
| `0x144670`, `0x1446A0`, `0x1446B8` | — | read | A 64-bit pair of masks: move a bit from the first to the second; test the first; test the second. |
| `0x1446D0`, `0x1446E0`, `0x1446E8`, `0x1446F8`, `0x1448B8` | — | skim | Riding tail: a field pair `+0xDF0`/`+0xDF4`; a static constructor. |
| `0x1448A8` | `playback_is_recording` | read | `PlaybackMan`'s `+0x70` is 3 (recording, [system.md](system.md)); from `rider_tick_begin` (2026-10-09). |
