# The back end, second pass: the accessors, outfits, saves and the riding tail

The functions in `0x140680`–`0x15C980` that [backend.md](backend.md) left skimmed (round of 2026-10-12): 373 functions, every one read as PLAN.md §4 asks (decompiled or disassembled, constants and gp words resolved, callers found with `code-calls`/`code-refs`). backend.md's prose stays the reference for the rules (prizes, medals, unlocks); this doc adds what each remaining function does. Many "functions" in the coverage map here are runs of inline accessors the compiler emitted but nothing calls; each row says what its run holds.

## The riding tail (`0x140680`–`0x1448B8`)

Not back end at all: the end of the rider's code. Three groups.
- **The rider interface** (`Rider+0x6C0`, adjust −0x6C0, one vtable per machine class such as `0x457E88`): `+0x14` the velocity (`Rider+0x1E0`), `+0x2C` the root's place (`+0x110`), `+0x34` a fixed object, `+0x3C` the rider's index (`+0x86C`), `+0x44` "a player" (`+0x874`), `+0x4C` "restarts with the race" (`+0x874` xor 1). The script actor's base (`Rider+0x6D0`, vtable `0x4598C8`, replaced by `0x459790` once the rider is built) is a row of empty methods.
- **The state and mode objects' destructors.** Each of the rider's states and physics modes (backend: `rider_machine_construct`, [physics.md](physics.md)) is a class with the Rider as a virtual base. Their deleting destructors follow the GCC 2 pattern (put the class's vtables back, copy adjusted vtables to the stack when not most derived, destroy the virtual base on flag bit 1, free on bit 0). The objects are embedded in the machine, so these only run through `delete`, which play never does; `machine_destruct` and `player_machine_delete` are the ones that matter, when a race's riders go.
- **The DangerMan's query** (`danger_level`, used by `danger_tick`, [scripts.md](scripts.md)): how close a rider is to an avalanche or a danger sphere, 0–3.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x140680` | `actor_base_delete` | read | The deleting destructor of the script actor's base class (vtable `0x4598C8`, installed at `Rider+0x6D0` by `rider_construct` before the rider's own `0x459790`): puts the base vtable back, frees the object when flag bit 0 is set. |
| `0x1406B0`, `0x1406D0` | — | read | The base actor's `+0x14` and `+0x2C`: return the address `0x4FEB20` (a bss object that 85 functions take by `lui`). |
| `0x1406E0` | — | read | `+0x34` of the base actor and of 36 rider-interface vtables (`Rider+0x6C0`'s, e.g. `0x457E88`): returns the address `0x4FEBA0`. |
| `0x1406C0`, `0x1406F0`, `0x1406F8`, `0x140700` | — | read | Base actor methods `+0x1C`, `+0x3C`, `+0x44`, `+0x4C`: return 0. |
| `0x1406C8`, `0x140708`, `0x140710`, `0x140718`, `0x140720`, `0x140728`, `0x140730` | — | read | Base actor methods `+0x24` and `+0x54` on that do nothing; `0x140710` is also `+0x5C` of 36 rider-interface vtables. |
| `0x140738` | `rider_clear_slots` | read | From `rider_construct`: clears the words `Rider+0x1F0`–`+0x2CC` (the lean `+0x1F0` among them), sets `+0x430` to −1 and the 64 words from `+0x5B8` to −1. Its range also holds unreferenced inline accessors: `+0x87C` set/get, `+0x5A4` (float), `+0x5A8`, `+0x5AC`, `+0x750`–`+0x75C` (floats), `&Rider+0x400`, `+0xAA0`, and copies of the vectors `+0x1B0` (forward), `+0x1A0`, `+0x1C0` (up). |
| `0x1408F0` | `rider_iface_position` | read | Rider interface `+0x2C`: `&Rider+0x110`, the root's place (and a duplicate copy after it). |
| `0x140910` | `rider_iface_velocity` | read | Rider interface `+0x14`: `&Rider+0x1E0`. Its range also holds a setter of `+0x1E0` (a quadword), a 4×4 matrix copy from `+0x160` through VU0 registers, and a copy of the vector `+0x370` (the ground normal). |
| `0x140968` | `rider_heading` | read | No caller or pointer (an inline copy): atan2 of the forward vector `+0x1B0`'s y over x, by `math_atan` (`0x31BCF0`) and the quadrant: x = 0 gives 0 (y = 0), +π/2 (y > 0), −π/2 (y < 0); x < 0 adds π for y > 0, subtracts it otherwise (gp−0x6E38…−0x6E2C: −π/2, π/2, π, π). Its range holds more accessors: `+0x780`, `+0x784`, `+0x77C`, `+0x430`, `+0x434` and whether `+0x434` < 17 or is 11–13, `&+0xAAC`, `&+0x490`, `&+0x4A0`, `+0xAB4`, `+0xAB8` (get/set), `+0x4D8` set, `+0xE8` get/set, the float `+0x470` set to −1, clamped at 0, tested ≥ 0 and ≥ 10, and `+0x474`–`+0x480` get/set. |
| `0x140B80` | `rider_iface_index` | read | Rider interface `+0x3C`: `Rider+0x86C`, the rider's index in the race ([sound.md](sound.md)). Then setters and getters of `+0x86C`, `+0x870` (the view), and setting `+0x874` or `+0x878` to 1. |
| `0x140BC0` | `rider_iface_is_player` | read | Rider interface `+0x44`: `Rider+0x874` (1 for a player's machine). |
| `0x140BC8` | `rider_iface_restarts` | read | Rider interface `+0x4C`: `+0x874` xor 1 (the AI riders; [gameflow.md](gameflow.md)). After it: `+0x878`; `+0x874` and `+0x87C` both set; `+0x884` get, and set with `+0x888` = −1; `+0x888`, `+0x3FC`, `+0x774`, `+0x778` get/set; `+0x790`, `+0x788` get. |
| `0x140C68`, `0x140C70`, `0x140C78`, `0x140C80` | — | read | Rider interface methods (in 34 vtables) that do nothing. `0x140C80`'s range: getters of `+0x898`, `+0x78C`, `+0xAA8`, the float `+0x5B4`, `+0xB00`, `+0xAC4`, and `+0xAC4` and not `+0xAD0` and `+0xAFC`. |
| `0x140CE0` | — | read | Returns `this` (in the vtable `0x459790`, the rider's actor `+0x34`); then a getter of `+0xB18`. |
| `0x140CF0` | `rider_set_meter_mode` | read | No caller (inline copy): stores `+0x304`, then `rider_meter_start`. The range: setters of `+0xB20`, `+0xB24` (float), `+0xB28`, `+0xB30`, `+0xB34`, `+0x308`; getters of `+0x304`, `+0xB20`, `+0xB2C` bit 0 and bit 1, `+0xB30`, `+0x308`. |
| `0x140D80`, `0x140EE0`, `0x141040`, `0x1411C0`, `0x141320`, `0x1415C8`, `0x141728`, `0x141888`, `0x1419E8`, `0x141B48`, `0x141CA8`, `0x141E08`, `0x141F68`, `0x1420C8`, `0x142228`, `0x1424D0`, `0x142630`, `0x142790`, `0x1428F0` | — | read | The deleting destructors of the rider's state and physics-mode classes, each a class with the Rider as virtual base (its pointer at `+0x14`, `+0x18`, `+0x50`, `+0x58`, `+0x80` or `+0xA0`), built by `rider_machine_construct` and `0x108FA8`: each puts back its own vtables (the base's at `Rider+0x6E8`, `0x459790` at `+0x6D0`, the class's interface at `+0x6C0`; with flags 0 it builds adjusted copies of the vtables on the stack, the GCC 2 construction-vtable pattern), then with flag bit 1 `rider_destruct`, with bit 0 `mem_free`. Only through the vtables (each in two: at `0x4596A4`…`0x45843C` and 0x48 later); the embedded objects are never deleted that way in play. Vtables in order: `0x459698`, `0x4595A0`, `0x4594A8`, `0x4592B8`, `0x4591C0`, `0x4590C8`, `0x458FD0`, `0x458ED8`, `0x458DE0`, `0x458CE8`, `0x458BF0`, `0x458AF8`, `0x458A00`, `0x458908`, `0x458810`, `0x458718`, `0x458620`, `0x458528`, `0x458430`. |
| `0x141480`, `0x142388` | `state_part_construct_4591c0`, `state_part_construct_458810` | read | `(this, most_derived)`: base constructors of two of those classes, each called once by `rider_machine_construct` (with 0): with `most_derived` set the Rider is built at `+0xB0` (`rider_construct`) and its pointer kept at `+0xA0` (`+0x80` for the second); then the class's vtables put on the Rider (`0x4591C0` or `0x458810` at `+0x6E8`, `0x459790` at `+0x6D0`, `0x459208` or `0x458858` at `+0x6C0`), with stack copies adjusted by the offset when not most derived. |
| `0x142A50` | `machine_destruct` | read | The machine base's destructor (vtable `0x458310` at `+0xDE8`): every embedded state and mode object's vtables put back, then the members destroyed in reverse: `+0xD20` (`0x2F60B0`), `+0xC70` (`0x2F0D10`), `+0xB40` (`0x2DEEF0`), `+0xB00` (`0x2E34F8`), `+0xAF0` (`0x2D4798`), `+0xAD0` (`0x2EF258`), `+0x9C0` (`0x2EA988`), `+0x610` (`0x2E61E8`), `+0x520` (`0x2E8118`), `+0x470` (`0x2DA610`), `+0x3B0` (`0x2DCAC8`), the tumble (`tumble_delete`), and with flag bit 1 the rider (`rider_destruct`), bit 0 the memory. Its range ends with accessors: `+0xDE0` (the physics mode), `+0xDE4` (the state), `+0xF40` set, `+0xE70`, "`+0xE20` set and the float argument < 1", and one that copies 8 bytes from `0x43CB20` + k × 8 to `+0xF44` and stores k at `+0xF38`. |
| `0x144068` | — | read | Does nothing (the word at `0x45813C`, in the riders' manager's vtable `0x458088`); its range holds an object's accessors: `+0x78`–`+0xA8`, arrays at `+0x20`, `+0x28`, `+0x40`, `+0x48`, `+0x5C`, `+0x70`, a counter `+0x0C` (get, set, increment, and ÷ 60 truncated: ticks to seconds, gp−0x6E28 = 0.016666668), `+0x08`, `+0x14`, `+0x18`, `+0x1C`, `+0x8C`. |
| `0x1441A0` | `danger_entry_release` | read | `(DangerMan, entry)`: the entry's state `+0x08` to 2 (free), the live count `+0x704` less one. |
| `0x1441B8` | `danger_level` | read | `(DangerMan, rider)`: the danger the rider is in, 0–3. 0 when its slot (`+0x70C` + rider × 12) is 0. Else, with the avalanche flag `+0x708`, `slides_near` at the rider's place (rider interface `+0x2C`): its distance (`+0x0C` of the answer) under 1200.446 gives 3, under 2999.697 2, else 1, returned when above the slot's. Then 1 when the slot's is 1; else the slot's when the place is inside one of the live entries (up to 64 of 28 bytes from `+0x04`: radius, state (2 free), centre at `+0x0C`; checked by axis, then the full distance squared ≤ radius²), else 1. |
| `0x144610` | — | read | Vtable `0x458058`'s `+0x0C`: calls `0x311680` (the anim object's destructor). |
| `0x144630` | — | read | No reference: an anim object's constructor (`0x3115F8`) with vtable `0x458058` at `+0x58` and `+0x60`, `+0x64` 0. |
| `0x1446E8` | — | read | Returns 0.0 (the word at `0x457F2C`, in the player rider-interface vtable `0x457E88`, and `0x45804C`). |
| `0x1446F8` | `player_machine_delete` | read | The player machine's deleting destructor (vtables `0x457F38` at `+0xDE8`, `0x457E40`, `0x459790`, `0x457E88` on the rider): the machine's base destructor `0x125EB8`, then `rider_destruct` (flag bit 1) and `mem_free` (bit 0). |
| `0x1448B8` | `riding_tables_static_init` | read | A static constructor: `riding_tables_init(1, 0xFFFF)`. |

## Player slots and the character save, by rider (NewPlayer, id 1)

Accessors that find a rider's slot (`newrace_slot_at`: the live order), its working slot record (`0x5349E0` + slot × 0x1C) and its character's save record in its profile's bank (`0x4A66A8` + profile × 0x9B50 + character × 0xF88). The player sees them as the default names (`PLAYER 1`, `JOUEUR 1`, …), free ride's extra rider wearing the player's character, the lodge's title (the last station), and the career flags the front end and the map read.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x145C38`, `0x145CB0` | `player_career_new`, `player_set_career_new` | read | `(iface, rider)`: the word `+0x000` of the rider's character record (profile by `rider_profile`, character the working slot's `+0x11` at the live position, `newrace_slot_at`), read and written. Read by `rider_restart` and `fe_flow_next` (free ride starts at Happiness while it is set); cleared on entering free ride and the results (`gamestate_freeride_enter`, `gamestate_results_enter`). |
| `0x145EF0` | `player_event_played` | read | `(iface, rider, type, event)`: the result record's `+0` (played) is non-zero (`charsave_result`). From the PDA messages `0x1E1598`. |
| `0x146070` | — | read | No caller. `(iface, rider, which, on)`: the flags' bit 12 (which = 1) or 13 set to `on`; `econ_set_flag`'s twin by rider. |
| `0x1466A0` | — | read | No caller. `(iface, rider)`: the current event's rival challenge shut bit: kind 5 (time) bits 6, 7, 8, else bits 9, 10, 11, by the event's peak (`0x43D5A4` + event × 100). |
| `0x1468B0` | — | read | No caller. `(iface, rider, character, peak, time, on)`: sets that bit (time ≠ 0: 6–8; else 9–11) in the record of the character given. |
| `0x146C10` | — | read | No caller. `(iface, rider, character, type, on)`: the peak challenge bit of types 6–11 (bits 14–19); other types nothing. |
| `0x146D98`, `0x146E10` | `charsave_last_place`, `charsave_set_last_place` | read | The word `+0x27C` (the last station, 0x11–0x15) of the rider's character record; set by `gamestate_start_enter` for a station event ([frontend.md](frontend.md) reads it for the lodge's title). |
| `0x146F40`, `0x147138` | `newplayer_set_name`, `newplayer_set_slot_name` | read | Copy 12 bytes (`0x4168D0`, Sony's `strncpy`) into the working slot's name, by position (`newrace_slot_at`) or by slot. |
| `0x146F88` | `newplayer_display_name` | read | `(iface, rider)`: the name shown. In a network game (`0x534530` set) riders 0 and 1 get the two consoles' names (`0x5349C8`, `0x5349B8`, swapped when `0x534538` is set). Else the working slot's name; when empty it is first filled by the language (options word `0x535010` bits 22–24: 0 `PLAYER %d`, 1 `JOUEUR %d`, 2 `SPIELER %d`, 3 `JUGADOR %d`, with rider + 1; other values leave it empty). From the standings and the screen before the race. |
| `0x147220`, `0x147290` | `newplayer_set_profile`, `newplayer_profile` | read | By position: the slot's `+0x0C`; setting a profile ≥ 0 also clears flag bits 0 and 2 and sets bit 0 to the slot's parity (so slot 1's player reads profile 1). |
| `0x147528` | — | read | By position: flag bit 1 set or cleared. |
| `0x147580`, `0x1475C0` | — | read | By position: flag bit 3 read, set. |
| `0x147618`, `0x147658` | — | read | By position: the slot's byte `+0x13` read, written. |
| `0x147698`, `0x1476D8` | — | read | By position: the word `+0x14` read, written. |
| `0x147718`, `0x147758` | — | read | By position: the word `+0x18` read, written. |
| `0x147828` | `newplayer_make_computer` | read | `(rider)`: its slot gets slot 0's character (`0x5349F1`) and flag bit 2 (a computer). Free ride's extra rider (called with 1). |
| `0x147898` | `newplayer_clear_computer` | read | `(iface, rider)`: its slot's character 0 and flag bit 2 cleared. |
| `0x147908` | `charsave_mail` | read | `(iface, rider)`: the address of the record's `+0xE38` (25 records of 8 bytes). |
| `0x147980`, `0x147A30` | `charsave_msg_flag`, `charsave_set_msg_flag` | read | Bit n of the 61 bits at `+0xF08`, read; set or cleared. (A negative n would round its word toward zero, never passed.) |
| `0x147B20`, `0x147BB0` | `charsave_peak_race_medals`, `charsave_peak_trick_medals` | read | The word `+0xBA0` + peak × 8 (first medals in the peak's races) and `+0xBA4` + peak × 8 (its slope style, big air and half pipe). |
| `0x147F10` | `difficulty_counter` | read | `(iface, which)`: profile 0's record for rider 0's character: which = 0 the counter `+0x286` (of the freestyle difficulty `+0x284`), else `+0x282`. |

## Stats (id 3)

The working stats table (`0x534F38`, [3 profiles][10 characters][7]) by rider, by profile and character, and from the save itself; what the buy-attributes screen and `stats_set_all` use.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x148158` | `stats_profile_stat` | read | `(Stats, rider, k)`: stat k (0–6; else 0xFF) of the character save itself (`+0xBDF` + k), the rider's character in bank `rider` (the rider index doubles as the profile). Only the buy-attributes screen calls it, with 0. |
| `0x148328` | `stats_char_limits` | read | No caller. `(out, Stats, rider)`: copies the rider's character's 15-byte record at `0x5302D8` (index, seven defaults, seven maxima) into `out`. |
| `0x1483A0`, `0x148410`, `0x148470`, `0x1484E0`, `0x148540`, `0x1485B0`, `0x148610`, `0x148680`, `0x1486E0`, `0x148750`, `0x1487B0`, `0x148820`, `0x148880`, `0x1488F0` | `stats_set_0`/`stats_get_0` … `stats_set_6`/`stats_get_6` | read | `(Stats, rider[, value])`: stat 0–6 of the working table `0x534F38` + profile × 0x46 + character × 7, by `rider_profile` and `rider_character`, written or read (signed byte). The setters' only caller is `stats_set_all`. |
| `0x148B78`, `0x148BC8`, `0x148C18`, `0x148C68`, `0x148CB8`, `0x148D08`, `0x148D58` | `stats_get_by_char_0` … `_6` | read | `(Stats, profile, character)`: stat 0–6 of the working table, for the front end's character screens. Each is followed by an unreferenced setter of the next stat `(Stats, profile, value, character)`. |

## The library: teardown and the network packet

The library's own helpers (backend.md, *The library and its interfaces*) and the whole-state packet sent between consoles (0xBB78 bytes with a CRC): the live set-up and slots, both players' character records and the whole of bank 2.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1499A8` | `be_data_delete` | read | The library data's destructor (gp−0x1EF8): frees the thirteen buffers held at gp−0x1F3C…−0x1E8C (each pointer cleared) and the save buffers (`0x1530C0`), then itself with flag bit 0. |
| `0x14A078`, `0x14DEE8` | — | read | A method that does nothing, and the library's wrapper that calls it with the data. |
| `0x14A130` | `position_of_profile` | read | `(p)`: the first race position (0–5) whose live slot (`0x535530` + slot × 0x1C by the live order) has flag bit 0 equal to p; −1 if none. From `mission_collectibles`, `reward_event_start` and three front-end screens. |
| `0x14A188` | `be_net_pack` | read | `(buffer)`: the live race setup (0x4C bytes), the live slots (0xA8) at `+0x4C`, bank 0's record of slot 0's character at `+0xF4` (0xF88), bank 1's of slot 1's character when slot 1 has one (`+0x107C`), then the whole of bank 2 (0x9B50) and the rule words `0x5302B8`–`0x5302D7` (0x20). |
| `0x14A5E0` | `be_net_unpack` | read | The reverse: the setup into the live copy and NewRace's revert (`+0x14`), the slots and NewPlayer's revert, the records into banks 0 and 1, bank 2, the rules; then the reverts of BAGT, Mission, Score and Stats. |
| `0x14DD98` | `be_library_delete` | read | The data's destructor (`be_data_delete(data, 3)`), the three modes' `+0x14`, the library freed and gp−0x1F04, −0x1F00 cleared. From `0x228008`. |
| `0x14DE28` | `be_reset_slot` | read | `(library, slot)`: `newplayer_slot_reset(data, slot)` when the data exists, then the BAGT reload (`0x14FCB0`) for the slot. From the front end's profile screens. |
| `0x14E048` | `be_net_size` | read | 0xBB78, the packet's size. |
| `0x14E050`, `0x14E0C0` | `be_net_send`, `be_net_receive` | read | `(library, buffer)`: `be_net_pack` then the CRC (`crc16_arc` `0x3E5EB8`, seed 0xFBEA) over all but the last 4 bytes, stored in them (unaligned); the receive only unpacks, checking nothing. From the online screens `0x1D59E8`, `0x1D5C70`. |

## The Network interface (id 7)

Per-player packets for an online race (0xC44 bytes, from the online code at `0x256BB0`, `0x257F20`): a player's set-up, slot, stats, trick assignments, outfit and results, unpacked into **the bank of the player's slot** (0 or 1), not bank 2. `net_begin` and `net_end` swap the two players' rule records around a race.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x14E130`, `0x14E1F8` | `net_commit`, `net_revert` | read | The Network interface's `+0x0C` and `+0x14` (vtable at `0x45A9B8`): the block `0x534530` (0x4B0 bytes: `+0x00` set in a network game, `+0x08` (`0x534538`) a flag: when 0 this console takes the other's AI slots and shared rules and keeps slot 0 in slot 1, the two names at `+0x488` and `+0x498`) copied to `0x534A88`, and back. |
| `0x14E2C0` | `net_player_size` | read | 0xC44, a player's packet. |
| `0x14E2C8` | `net_pack_player` | read | `(iface, slot, buffer)`: the words gp−0x1F38, −0x1F34 (`+0xC3C`, `+0xC40`); the live setup (0x4C); the six live slots (`+0x68`); the slot's own record again (`+0x4C`) and its character (`+0x110`); from bank `slot`, that character's record: the stats (`+0x111`, 7 bytes), the 85 trick assignments of 6 bytes (`+0x118`), the outfit states (`+0x316`, 0x834), the 26 result records (`+0xB4C`, 0xD0); the rule words `0x5302B8`–`0x5302D7` (`+0xC1C`). Slot 0 or 1, from the online code (`0x256BB0`, `0x257F20`). |
| `0x14E5C8` | `net_unpack_player` | read | The reverse into bank `slot` (0 or 1): the gp words, the setup (NewRace's revert); when `0x534538` is 0, slots 2–5; the slot's record (NewPlayer's revert); the shared rule words `0x5302D0` (same condition) and the slot's own 12 bytes of rules; then the character's record is reset (`charsave_reset(…, 1)`, `0x156880` on the bank) and filled with the outfit states, results, stats and trick assignments; BAGT's revert. |
| `0x14E9C0` | `net_copy_bank` | read | `(iface, to, from)`: `bank_copy` of the whole bank. |
| `0x14E9F8` | `net_begin` | read | Bank 2 reset (`bank_reset(…, 0)`); when `0x534538` is 0, slot 0's record copied to slot 1 and bank 0 copied to bank 1; then `net_swap_rules`. |
| `0x14EA90` | `net_end` | read | The reverts of Stats and Aggression, then `net_swap_rules`. |
| `0x14EB08` | `net_swap_rules` | read | Swaps the two players' rule records (`0x5302B8` and `0x5302C4`, 12 bytes): words 1 and 2 whole, of word 0 only bits 0 and 3. |
| `0x14EBB8`, `0x14EBD8` | `net_set_name`, `net_set_other_name` | read | `strcpy` (`0x4162E4`) into `0x5349C8` and `0x5349B8`. |
| `0x14EBF8` | `net_save_slot` | read | `(iface, slot)`: `0x1569C0(bank slot, its character)` and the six live slots kept at `0x534488`. |
| `0x14ECA0` | `net_restore_slot` | read | `(iface, slot)`: `0x1569F8(bank slot)`; when `0x534538` is 0, slot 0 back from slot 1's copy; slots 1–5 back from the kept copy; NewPlayer's and BAGT's reverts. |

## Outfits (Bolt, id 9) and the outfit states

The bolt manager (`0x4A6150`): the outfit data loaded in full for the front end (`bolt_build`), and for a race cut down to what the race can need (`bolt_compact`), with each character's run of items, links, hand matches and defaults indexed (30 characters). Each character record keeps a state per item (`+0x290`: id, flags 0x02 owned, 0x04 chosen, 0x10 worn); the front end works on "worn" and reverts it to "chosen" when it starts (`outfit_revert_all`), the race adds "chosen" to "worn" and the hand matches (`bolt_game_setup`). The item record's layout is in [../formats/rider.md](../formats/rider.md) §8.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x14AC70` | `rider_bank_and_character` | read | `(iface, rider, &character)`: the character out, the profile (`rider_profile`) returned. |
| `0x14ACB0` | `outfit_states_set` | read | `(iface, bank, character, states)`: copies 0x834 bytes (the 0x20D states) into the record's `+0x290`. From the outfit shop's `0x19B818`. |
| `0x14ACF8` | — | read | No caller: `charsave_bolts_init` on a bank and character's record. |
| `0x14ADA8`, `0x14ADD8` | `outfit_state`, `rider_outfit_state` | read | The address of state k (`+0x290` + k × 4) of a bank and character's record, or of a rider's (no caller for the second). |
| `0x14AE28`, `0x14AE60` | `outfit_states`, `rider_outfit_states` | read | The states' address and their count (`+0x28C`) out; the second by rider (no caller). |
| `0x14AF10` | `outfit_revert_all` | read | Every state of every character in the three banks: worn (0x10) set to the chosen bit (0x04). From `femodule_load`. |
| `0x14B1B0` | — | read | No caller: `0x1523D8` on the rider's record. |
| `0x14B2F8`, `0x14B378` | — | read | No caller: the character's items whose byte 1 is 0, counted; copied out (0x38 bytes each). |
| `0x14B478` | `outfit_points` | read | `(iface, bank, character)`: the sum of the weights (`+0x0C`) of the worn items. From the equip screen. |
| `0x14B700` | `char_icons_file` | read | Character 0–9 (a jump table at `0x45A1C0`): `data/char/<x>txp.big|<name>_icons.ssh` (moby, kaori, arielle, mac, zoe, grommet, elise, rocco, psymon, deiter); else 0. From the equip screen and its preview. |
| `0x14B7A8`, `0x14B920` | `outfit_worn_textures`, `rider_worn_textures` | read | `(iface, bank, character, out)`: each worn item with a texture name (`+0x2C`), its name filled (`bolt_texture_name`) into 256-byte slots, a name already listed not counted twice; returns the count. The second by rider (no caller). |
| `0x14BBA0` | — | read | No caller: `bolt_texture_name` by rider. |
| `0x14BC18` | `outfit_worn_parts` | read | No caller. The same for the worn items' part files (`+0x28`), copied as they are. |
| `0x14BD78`, `0x14BD98` | `bolt_build_fe`, `bolt_build_game` | read | `bolt_build` on the manager `0x4A6150` (from `femodule_load` and `chardb_load`), `bolt_compact` (from `gamemodule_load`). |
| `0x14BDB8` | `bolt_manager` | read | `0x4A6150`. Its range also holds three unreferenced wrappers of `0x14C548`, `0x14C590`, `0x14C5D8` on the manager. |
| `0x14C2B0`, `0x14C320`, `0x14C3C8`, `0x14C488` | `bolt_index_items`, `bolt_index_links`, `bolt_index_hands`, `bolt_index_defaults` | read | Per character (30): the count and first index of its run in the items (`+0x2C`, `+0xA4`), links (`+0x20C`, `+0x284`), hand matches (`+0x2FC`, `+0x374`) and default outfits (`+0x3EC`, `+0x464`); the last three clear their tables first. |
| `0x14C548`, `0x14C590`, `0x14C5D8` | — | read | `(manager, character, id, value)`: an item's byte `+0x10`, byte `+0x01`, short `+0x0C` (the weight) set. Only from the unreferenced wrappers. |
| `0x14C620`, `0x14C658` | `bolt_manager_new`, `bolt_manager_delete` | read | The bolt manager's constructor (`+0x00`–`+0x28` cleared) and deleting destructor (`bolt_clear`, then freed with flag bit 0); from `backend_statics`. |
| `0x14C6A0` | `bolt_build` | read | Once (while the defaults table `+0x10` is unset): `bolt_clear`, `bolt_load`, the four indexes; when items had been loaded before, every state of the three banks gets worn = chosen (as `outfit_revert_all`). |
| `0x14C7A0` | `bolt_compact` | read | The game's copy of the outfit data (`Game Bolts`, `0x45A228`): marks (`+0x34` bit 0x80) the items a race can need: for the two players' slots (working NewPlayer, bank = slot), an override character's (slot byte `+0x12`, 10–29) items all, a character's worn items, and its reward items (`+0x34` 0x100, 0x200, 0x400, 0x800) worn or not owned (a reward can be given in the race); every worn item of bank 2's ten characters; every item of characters 10–29. Copies them, with their strings (`+0x18`–`+0x24`, `+0x2C`, `+0x28`, and `+0x14` for reward items only) and the hand matches, into one allocation; `bolt_clear`; the manager points at the copy (links and defaults gone); `+0x30` 0. |
| `0x14D068` | `bolt_game_setup` | read | Every state of the three banks: chosen (0x04) adds worn; for each of the character's hand matches whose left item is chosen, the right item worn; the item with id 4 (`board_PDA_NIS`, the PDA, slot 11) worn; then `bolt_compact` and the four indexes again. The PDA's step ported (2026-10-16, `ssx3-game`'s `rider::outfit`, `PDA_ITEM`); the chosen and hand-match steps 2026-10-20 (`ssx3_save::race_worn`). The hand matches (152, `(character, left, right)`) are what put the in-game parts on: every character's cutscene head (84) brings its Head (86, `HeadA_H`), its cutscene hands (124) its in-game hands (126, or 130 for Zoe), its right-hand dummy (125) the model-less 127. |
| `0x14D240` | `bolt_clear` | read | Frees the block (`+0x00`) and `+0x18`, clears the pointers and counts and the eleven 30-entry tables. |
| `0x14D448` | `bolt_item_index` | read | `(manager, character, id)`: the item's index, from the character's index table (`+0x4DC`) when built, else by search; −1 if none. |
| `0x14D4C8`, `0x14D558` | `bolt_child_count`, `bolt_first_child` | read | `(manager, character, parent)`: from the child tables (`+0x11C`, `+0x194`) when built, else by a search of the run (sorted by parent). |
| `0x14D908` | `bolt_item_under` | read | `(manager, item, id)`: 1 when `id` is the item's parent or an ancestor's (up the parent ids). From `fe_cheat_code`. |
| `0x14D9D0` | `bolt_char_first` | read | The character's first item record (0 for none). After it, unreferenced: the first index, the link count, and the number of links of an item. |
| `0x14DAA0`, `0x14DAC0` | — | read | `(manager, character, item[, &count])`: the first link of the item (sorted by item) and how many; the first wrapper discards the count (no caller). |
| `0x14DC00`, `0x14DC10` | `bolt_hand_count`, `bolt_hands` | read | The character's hand matches: count, first record. |

## Characters (id 2)

The charDB record of a rider's character.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x14EE28`, `0x14EE58`, `0x14EF00`, `0x14EF70`, `0x14F108`, `0x14F138`, `0x14F170`, `0x14F1B0`, `0x14F1E0`, `0x14F210` | `char_full_name`, `rider_character_record` (its first name), `char_last_name`, `rider_goofy`, `char_blood_type`, `char_female`, `char_age`, `char_height`, `char_nationality`, `char_index` | read | `(iface, rider)`: the rider's character's charDB record (`0x530370` + character × 0x88): the full name `+0x00`; the first name `+0x20`, or for an override character (10–29, `rider_override`) its eight-byte name at `0x43F638` + override × 8 (as `char_first_name`); the last name `+0x30`; `+0x44` ≠ 0 (goofy); `+0x4C`; `+0x5C` ≠ 0; the age `+0x60`; the strings `+0x64` and `+0x74`; the index `+0x84`. |

## Options (id 4) and the quick messages

The options block (`0x535010`, 0x288 bytes, saved in the global save) holds a word of bit fields (the language in bits 22–24) and the ten online quick messages. Its layout (2026-10-14): the word; byte 4, whose two low bits `options_defaults_audio` sets to 1 (the only reference by its address; what reads it isn't found); bytes 5 and 6 the screen position's y and x; the quick messages from `0x535017`. The block is in bss, so zero at boot but for what `options_defaults` (`0x14F418`) writes; the quick messages are written only by the online screens (`quick_messages_default` from `net_quickmsg_reset_answer`, `quick_message_default` from `net_quickmsg_typed`).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x14F2A8`, `0x14F360` | `options_commit`, `options_revert` | read | The Option interface's `+0x0C`, `+0x14` (vtable `0x45A9E8`): the working options `0x535010` (0x288 bytes) copied to the live `0x535298`, and back. |
| `0x14F418` | `options_defaults` | read | From the constructor: `options_apply` (`0x14F6B8`), `options_defaults_hud` (`0x14F670`), `0x14F4F8` (the display defaults, [ui.md](ui.md)), `options_defaults_audio`. |
| `0x14F670` | `options_defaults_hud` | read | Clears bits 30 and 31 of the options word `0x535010`, then the commit. Also from the front end's `0x18C1F0`. |
| `0x14F6B8` | `options_apply` | read | The Option interface's commit, through its vtable. |
| `0x14F6E8` | `quick_message_hash` | read | `(iface, k)`: the hash (`name_hash`) of `kT_206QuickMessage%d` with k. |
| `0x14F718` | `quick_message` | read | `(iface, k)`: the k-th of ten 64-byte strings at `0x535017` (in the options block, so saved with them); 0 when empty. From the online keyboard (`fe_keyboard_quick_message`) and two lobby screens. |
| `0x14F758`, `0x14F7C8` | `quick_message_default`, `quick_messages_default` | read | Message k (or all ten) set to its localised default: the string of `kT_206QuickMessage<k>` from the game's string table (the context gp−0x848, `+0x8C`'s vtable `+0x24`), copied with `0x3DC670` (EA's bounded copy). |
| `0x14F908` | `rules_swap` | read | Swaps the two players' 12-byte rule records `0x5302B8` and `0x5302C4` whole (unlike `net_swap_rules`). From `gamecomm_sync_at_load`. |

## Trick assignments (BAGT, id 6) and the grab table

The Uber trick screen's records (6 bytes per slot k: byte 1 the trick assigned, `+2` the tricks still for sale, `+4` those available) and the grab table at `0x45AAD8` the riding reads.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x14FDF0` | `bagt_assign` | read | `(iface, rider, k, trick)`: byte 1 of record k (6 bytes, `0x5308C0` + profile × 0x13EC + character × 0x1FE + k × 6) set; returns 1. From the Uber trick screen. |
| `0x14FE78` | `bagt_buy` | read | `(iface, rider, k, bit)`: clears that bit of the record's `+2` (the tricks still for sale); returns 1. |
| `0x150028`, `0x1500B8` | `bagt_trick_for_sale`, `bagt_trick_available` | read | `(iface, rider, k, bit)`: that bit of `+2`, of `+4`. |
| `0x150000` | `bagt_slot_tricks` | read | `(iface, ?, grab, &count)`: the grab's Uber list (`0x45AAD8` + grab × 20, `+0x10`) and its count (`+0x0C`). |
| `0x150148`, `0x150168`, `0x1501A8`, `0x1501C8`, `0x1501E8` | `grab_rec_0`, `grab_rec_2`, `grab_rec_6`, `grab_rec_8`, `grab_tweak_trick` | read | `(iface, ?, grab)`: the u16 at `+0`, `+2`, `+6`, `+8`, `+0x0A` of the grab's 20-byte record at `0x45AAD8` (`+4` is the trick id, `0x150188`; `+0x0A` the tweaked trick). From `grab_state` and the AI's grab, tweak and Uber picks. |
| `0x150338` | `grab_uber_anim` | read | `(iface, rider, grab, level)`: the Uber's anim: four overrides have their own (Gutless, 24, and Stretch, 20, and Canhuck, 28, on grab 4: 0xD1, 0xD2, 0xD3; Snowballs, 25, on grab 9: 0xD4); else the list entry's `+2` for `grab_uber_index` (`0x14FF18`), 0x1B6 when none. |
| `0x1505B0` | `trick_table_rate` | read | `(iface, k)`: the second word of pair k of the table at `0x530000` (8 bytes each, set by `chardb_load`). From `trick_start`. |

## Money, outfit helpers, saves

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1511E8` | `econ_collectible_value` | read | `(iface, kind)`: 1000 for kind 1, 2000 for kind 2, else 500. From `group_collect` (the collectibles, [scripts.md](scripts.md)). |
| `0x1513D8` | `charsave_delete` | read | Frees a record's item index (`+0x288`) and, with flag bit 0, the record. From `0x15B098`. |
| `0x151628` | `outfit_revert` | read | One record: each state's worn bit (0x10) set to its chosen bit (0x04). From `save_profile_load`. |
| `0x151CB8` | `charsave_set_item_owned` | read | `(record, id, on)`: the item's owned bit (0x02) set or cleared (no check for an item missing from the index). From `bolt_unlock` and `fe_cheat_code`. |
| `0x152158` | `outfit_relink` | read | `(record, &ran)`: for each of the character's items flagged `+0x34` 0x1000 and worn, `ran` = 1 and `outfit_run_links(record, id, 1)`; 0 when one fails, else 1. From `outfit_equip`. |
| `0x152260` | `outfit_keep_defaults` | read | As [rider.md](rider.md) says; returns 0 when an `outfit_wear` fails, else 1. |
| `0x1523D8` | `charsave_item_has` | read | `(record, id, mask)`: every bit of `mask` set in the item's state (the index not checked for −1). From `outfit_equip`. |
| `0x152458` | `profile_hint_flag` | read | `(record, peak)`: any of the peak's event bits set in `+0xACC`, by the masks at `0x45A3E0`: peak 1 events 0, 1, 5, 8, 11, 14, 17, 18; peak 2 events 2, 3, 6, 9, 12, 15, 19, 20; peak 3 events 4, 7, 10, 13, **15**, 16, 21 (Ruthless's back country is in peak 3's mask too). From `profile_hint_seen`. |
| `0x1524A0` | `charsave_set_event_done` | read | Bit n of `+0xACC` set or cleared (backend.md). |
| `0x1526F8` | `save_buffer` | read | The 512 KB buffer (`save file buffer`, gp−0x1ECC), allocated once; marks it in use (gp−0x1EC8). From the online screens. |
| `0x152740` | `save_buffer_after_net` | read | That buffer + 0xBB78 (past a `be_net_send` packet). From `gamemodule_load`. |
| `0x152770`, `0x152798` | `save_file_free`, `save_buffer_free` | read | Free the save's file buffer (gp−0x1ED0) after a build; free the 512 KB buffer and clear its flag. |
| `0x1529B8`, `0x152C18` | `save_settings_size`, `save_profile_size` | read | 0xCCC and 0x9B61. |
| `0x1530C0` | `save_delete` | read | Frees the Save interface's object (gp−0x1ED4) and the file buffer. From `be_data_delete`. |

## Collectibles and big challenges (Mission, id 10)

Each event record (`+0x004` + event × 12) is a count byte and a 64-bit mask of the collectibles found; **the count byte is the mask's population count**, rewritten whenever a bit is set. The big challenges (88 records of 36 bytes at `0x43EA10`: `+0x00` id, `+0x04`–`+0x0C` text hashes, `+0x10` event, `+0x1A`/`+0x1B` the initial bits, `+0x22` the music) are found by id; their bits live in **profile 0's record of rider 0's character**, whoever rides.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1533C0` | `event_collectible_total` | read | `(iface, event)`: the signed byte at `0x43F670` + event: 30, 35, 30, 25, 30 (the races), 30, 30, 30 (slope style), 2, 4, 5 (big air), 4, 5, 8 (half pipe), 44, 44, 44 (back country), 5 for each station. From `map_event_details`. |
| `0x153468`, `0x153590` | — | read | `(iface, rider, event)`: the count bytes (`+0x004` + event × 12) summed over 17 records from `event` (no caller), or that one record's (from `map_event_details`). |
| `0x153508` | `mission_found_count` | read | `(iface, rider, k)`: the count byte of the record for the current event (`0x52FFF0`) + k. From `0x30C190`. |
| `0x1536F8` | `mission_collectibles_found` | read | `(iface, bank, character, peak)`: the count bytes summed over the 22 event records whose event's peak (`0x43D5A4` + i × 100) is `peak`. From `fe_goal_detail`. |
| `0x1538C8` | — | read | No caller: the address of the mask (`+0x008` + (current event + k) × 12). |
| `0x153958` | `mission_collectible_found` | read | `(iface, rider, bit, k)`: that bit of the current event's (+ k) 64-bit mask. From `group_add_members`. |
| `0x153A18` | — | read | No caller: `(iface, rider, k, &mask)`: stores a whole mask and recounts its bits into the count byte. |
| `0x153B70` | `mission_collectible_set` | read | `(iface, rider, bit, k)`: sets the bit and recounts (the count byte is the number of bits set). From `group_member_found`. |
| `0x1542B0` | `challenge_index` | read | `(iface, id)`: the index (0–87) of the big challenge with that id in the table at `0x43EA10` (36 bytes each); −1 when none (its callers don't check). |
| `0x153CF8`, `0x153D48`, `0x153D98` | `challenge_text_0`, `_1`, `_2` | read | `(iface, id)`: the localised strings for the hashes at `+0x04`, `+0x08`, `+0x0C` of the challenge's record (the string table, gp−0x848 `+0x8C`, `+0x24`). From the lodge screen `0x1F7460` (two; the second has no caller). |
| `0x153E40`, `0x153E98`, `0x153EF0`, `0x153F48` | `challenge_bit1`, `challenge_available`, `challenge_bit2`, `challenge_bit4` | read | `(iface, id)`: bit 1, 0, 2, 4 of the challenge's word (`+0x118` + index × 4) in **profile 0's record of rider 0's character**. From the scripts (`wscript_mission_query`, `0x307030`, `0x3071E8`). |
| `0x154080`, `0x1540F0`, `0x154160`, `0x1541D0`, `0x154240` | `challenge_set_bit0` … `challenge_set_bit4` | read | `(iface, id, on)`: bit 0–4 of the same word set or cleared. From the scripts (`0x307030`, `0x3071E8`). |
| `0x153FA0`, `0x153FD8`, `0x154010`, `0x154048` | `challenge_event`, `challenge_word_14`, `challenge_short_18`, `challenge_word_1c` | read | `(iface, id)`: the record's `+0x10` (the event it belongs to), `+0x14`, the short `+0x18`, `+0x1C` (the first two no caller; the others from the scripts). |
| `0x1542E8`, `0x154310` | `event_challenge_count`, `challenges_in_event` | read | The number of big challenges whose event (`+0x10`) is the current event, or a given one. |
| `0x154350` | `challenges_done_in_event` | read | Those of an event that are done (`charsave_big_challenge_done`). From `map_event_details`. |
| `0x154450` | `mission_peak_challenges_done` | read | `(iface, peak)`: the done challenges whose event (0–21) is on the peak. From `mission_big_challenges`, `reward_challenge_done` and the map. |
| `0x1545F8`, `0x154620` | `event_challenge_id`, `challenge_id_in_event` | read | `(iface, n[, event])`: the id of the n-th challenge of the current (or a given) event, 0 when there are fewer. |
| `0x154810` | `big_challenge_music` | read | `(iface, id)`: the short `+0x22` of the challenge's record, 0 when not found. From `music_challenge_end`. |
| `0x154848`, `0x154850` | — | read | Do nothing; from the chunk resolver's block loaded and unloaded callbacks. |
| `0x154858`, `0x154908` | `mission_save`, `mission_load` | read | The Mission interface's `+0x1C`, `+0x24`: the 23 event records (0x114 bytes) and the 88 challenge words (0x160) of profile 0's record of rider 0's character, then the interface's `+0x08`, written to (vtable `+0x0C`) or read from (`+0x14`) the stream. |

## Results, rivalries and banks (Score id 8, Aggression id 12)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x154A18` | `score_new` | read | The Score interface's constructor: vtable `0x45A8C8`, then `score_reset`. |
| `0x154A58` | `score_reset` | read | Score's `+0x14` (revert): `+0x10`, `+0x14` 0, the two ranks `+0x18`, `+0x1C` −1, both run-stat blocks (`+0x20`, 0x160 bytes) cleared, each profile's place (`+0xCC`, `+0x17C`) −1. |
| `0x155158` | `score_record_best` | read | `(iface, ?, event, type)`: the first (best) record's value of the event's records row, 0 with no row. From `map_event_details`. |
| `0x1552F8` | `charsave_career_bests` | read | `(iface, bank, character)`: the address of the record's `+0xDE4`. From `0x1F68D8`. |
| `0x1558B8`, `0x155A18` | — | read | No caller. In World Circuit (the setup's mode byte `0x52FFF9` 0) and for a profile below 3: a rider's result record's gold count (`+2`), and `charsave_set_medal` for the rider; else 0 / nothing. |
| `0x155B20` | `rider_relation` | read | `(iface, a, b)`: the relation of b's character toward a's (`+0xBC1` + a's character × 3 in b's profile's record), but 2 when a's character is the location's rival (`location_rival`). From `0x2A1548`. |
| `0x156110`, `0x156220` | `aggression_save`, `aggression_load` | read | Aggression's `+0x1C`, `+0x24`: the number of riders (`0x52FFE0`), then for each rider its profile's ten rivalry records of its character (3 bytes each), to and from the stream. |
| `0x156328` | — | read | No reference: leaves the current back-end mode (its `+0x1C`) and enters the one whose number `*p` holds (`+0x24`), setting gp−0x1EFC; `be_set_mode` by pointer. |
| `0x156828` | `bank_reset` | read | `(bank, flag)`: `charsave_reset` for its ten characters. From `chardb_load`, `newplayer_slot_reset`, `net_begin`. |
| `0x156880` | `bank_reset_relations` | read | `charsave_reset_relations` for the ten characters of a bank. From `net_unpack_player`. |
| `0x1568C8` | `bank_copy` | read | `(to, from)`: the ten records copied, each keeping its own item index (`+0x288`), which is then rebuilt from the copied states (all −1 up to the id count gp−0x1F78, then id → state). |
| `0x1569C0`, `0x1569F8` | `charsave_stash`, `charsave_unstash` | read | A record (bank, character) copied to `0x4C3A90` with its character kept (gp−0x1E94); copied back into that character's record of a bank. From `net_save_slot`, `net_restore_slot`. |

## Rewards (id 13), the results log, and the unit's statics

The parsed rewards table (`0x4C3898`; [../formats/rewards.md](../formats/rewards.md)), the gallery's owned bits by kind (`+0xF30` posters, `+0xF36` cards, `+0xF45` art, `+0xF52` videos, `+0xF53` figures, `+0xF57` the extra characters), the radio's songs (`+0xF70` bought, `+0xF78` in the playlist, `+0xF80` a radio word), and the results log the results screen reads (`0x4C38F0`: per milestone, what it gave).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x156BE0`, `0x156C00`, `0x156C20`, `0x156C40`, `0x156C60`, `0x156C80`, `0x156CA0`, `0x156CC0` | `rewards_trophies`, `rewards_medals`, `rewards_passes`, `rewards_posters`, `rewards_cards`, `rewards_art`, `rewards_figures`, `rewards_videos` | read | No caller: the parsed rewards table's (`0x4C3898`) record pointers `+0x08`, `+0x0C`, `+0x10`, `+0x14`, `+0x18`, `+0x1C`, `+0x20` (figures, type 7), `+0x24` (videos, type 6). The rest of the table (`rewards_parse`): `+0x04` the file, `+0x28` characters, `+0x2C` the string pool, the counts at `+0x30`–`+0x50` in the same order. |
| `0x157280` | `reward_kind_total` | read | `(iface, kind)`: 3 posters, 4 cards, 5 art, 6 videos, 7 figures (the counts below), 8 the constant 20; else 0. |
| `0x157320`, `0x157340`, `0x157360`, `0x157380`, `0x1573A0`, `0x1573E0` | `rewards_poster_count`, `rewards_card_count`, `rewards_art_count`, `rewards_figure_count`, `rewards_video_count`, `rewards_character_count` | read | The counts `+0x3C`, `+0x40`, `+0x44`, `+0x48`, `+0x4C`, `+0x50` (43, 116, 100, 28, 2, 20 on the disc). |
| `0x1573C0` | `reward_song_count` | read | The sound object's `+0x504` (`sound_object`): the radio's songs. From `fe_cheat_code`. |
| `0x157400` | `bits_count` | read | `(?, n, bytes)`: the set bits among the first n of a byte array (bit i % 8 of byte i / 8). |
| `0x157460`, `0x1574A0` | `bits_set`, `bits_get` | read | `(?, i, bytes)`: bit i % 8 of byte i / 8 set; read. |
| `0x1574D8` | `reward_kind_item_owned` | read | `(iface, bank, character, kind, i)`: item i of kind 3–7 owned (`bits_get` on `+0xF30`, `+0xF36`, `+0xF45`, `+0xF52`, `+0xF53`), kind 8 `reward_extra_char_is_owned` with i + 10; else 0. From `fe_gallery_owned`. |
| `0x157588` | `reward_kind_owned` | read | The same kinds counted (`bits_count` over the kind's total; characters `reward_extra_chars_owned`, 20 bits from `+0xF57`). |
| `0x157630`, `0x157690`, `0x1576F0`, `0x157750`, `0x1577B0`, `0x157810` | `reward_posters_owned`, `reward_cards_owned`, `reward_art_owned_count`, `reward_figures_owned`, `reward_videos_owned`, `reward_extra_chars_owned` | read | `(iface, bank, character)`: the owned count of each kind; the last also from the rider-details screens. |
| `0x157B78`, `0x157BE0` | `player_peak_pass_pending`, `charsave_peak_pass_pending` | read | `(iface, rider` or `bank, character, peak)`: the flags' bit 12 for peak 1, bit 13 for peak 2 (the pass not yet given); else 0. |
| `0x157DD0`, `0x157E10`, `0x157E50`, `0x157E90`, `0x157ED0`, `0x157F50` | `reward_poster_owned`, `reward_card_owned`, `reward_art_owned`, `reward_figure_owned`, `reward_video_owned`, `reward_extra_char_is_owned` | read | `(iface, bank, character, i)`: one owned bit (the last: bit character − 10 of `+0xF57`; also from `fe_cheatchar_new`). |
| `0x157F90` | `reward_grant_kind` | read | `(iface, bank, character, kind, i, pay)`: `reward_grant_poster`, `_card`, `_art`, `reward_grant_video`, `_figure`, or `reward_unlock_character(…, i + 10, pay)`; else 0. From `fe_gallery_buy`. |
| `0x1584E0` | `reward_grant_video` | read | `(iface, bank, character, i, pay)`: the video's owned bit; with `pay`, its price spent (the short at `+0x0C` of its 16-byte record, × 10 when positive; `econ_spend`). |
| `0x1585C8` | `reward_grant_song` | read | `(iface, bank, character, song, pay)`: bit `song` of the 64-bit **songs bought** `+0xF70`; with `pay`, **5,000** spent. From `fe_radio_buy_song` and `fe_cheat_code`. |
| `0x158770`, `0x158868` | `reward_radio_mode`, `reward_set_radio_mode` | read | The word `+0xF80` of a record, read (`fe_audioopt_new`, `audio_race_enter`) and written (`fe_audioopt_event`). |
| `0x158798`, `0x158890` | `reward_songs_owned`, `reward_set_songs_owned` | read | The 64 bits `+0xF70`, read (`fe_radio_new`) and written (`fe_radio_event`). |
| `0x1587C0`, `0x1588B8` | `reward_playlist`, `reward_set_playlist` | read | The 64 bits `+0xF78` (the songs in the playlist), read (`fe_radio_new`, `audio_race_enter`) and written (`fe_radio_event`, `fe_cheat_code`). Inline after the getter, unreferenced: the count of `+0xF70`'s bits. |
| `0x158828` | `reward_playlist_count` | read | The bits set among the 64 of `+0xF78`. From `fe_audioopt_new`. |
| `0x158920` | `reward_earnings_goal` | read | `(iface, peak)`: the word at `0x45AC68` + peak × 4 (the earnings path's goal). From the map and `0x1E37A8`. |
| `0x1589D0` | `reward_best_value` | read | `(iface, bank, character, event, type)`: the result record's best value (`+4`), 0 with no record. From `fe_goal_detail`. |
| `0x158CF0`, `0x158DC8` | `reward_collectible_goal`, `reward_challenge_goal` | read | `(iface, bank, character, peak)`: the count the next tier needs: the smallest threshold (`0x45AC08` / `0x45AC38` + peak × 16) among the tiers better than the current one (`reward_meets`); 0 at the top. From `reward_event_start` and the explore checks. |
| `0x158F90`, `0x158FA0` | `reward_log`, `reward_log_count` | read | The results log `0x4C38F0`; `reward_log_total` of it (from `ov_open_event_screen`, `ov_after_close`; Ghidra's name for it is shared with `0x15A7C0`). Inline after: the log's first word. |
| `0x159820`, `0x159CD8` | `reward_pay_rider`, `reward_grant_milestone_rider` | read | `reward_pay_prize` and `reward_grant_milestone` with the rider's profile and character. The first from `trick_reward`; the second has no caller. |
| `0x15A4F8`, `0x15A580` | `reward_log_new`, `reward_log_clear` | read | The log (0x198 bytes): ten bit-set pointers at `+0x174` + kind × 4 (kind 0 `+0x146`, 2 `+0x170`, 3 `+0x147`, 4 `+0x14D`, 5 `+0x15C`, 7 `+0x169`, 8 `+0x16D`; kinds 1, 6 and 9 none), then cleared: 0x174 bytes zeroed and the item (`+0x04`, a short) −1. Kind 0's set is one byte for twelve trophies (it would run into the posters'). |
| `0x15A620`, `0x15A660` | `reward_log_bit_set`, `reward_bit` | read | Bit i of a byte array set; read (the results screen `0x1FF800`). |
| `0x15A698` | `reward_log_add` | read | `(log, milestone, kind, value)`: kinds 0–7 set bit `value` in the kind's set and count one in the milestone's ten bytes (`+0x06` + milestone × 10 + kind); kind 8 stores `value` (the character) in that slot's byte 8; kind 9 sets its byte 9 to 1 and the item `+0x04` to `value`. |
| `0x15A760` | `reward_log_total` | read | The 320 bytes of the 32 milestones summed (kind 8's byte holds a character, so it is a "something to show" test, not a count). |
| `0x15A7C0`, `0x15A7D8` | `reward_log_count`, `reward_log_bits` | read | `(log, milestone, kind)`: the count byte; `(log, kind)`: the bit set's pointer. From the results screen. |
| `0x15A7E8`, `0x15A840` | `rewards_table_new`, `rewards_table_delete` | read | The table: `+0x00` −1 (no load pending), the pointers and counts 0 (but not `+0x28` and `+0x50`); deleting is `rewards_table_clear`, then freed with flag bit 0. |
| `0x15AE70` | `rewards_table_clear` | read | A pending front-end load (`+0x00` ≥ 0) cancelled (the loader at the context's `+0x7C` + 0x1A70: `0x19DC58`, `0x19D4F0`); the file freed; everything cleared, `+0x00` −1. |
| `0x15AF30` | `rewards_poll_load` | read | No caller: when the front-end load (`+0x00`) is done (`0x19E270`), parse its data (`0x19E368`) and release the slot. |
| `0x15AFB0` | `rewards_name` | read | `(table, kind, i)`: the first word (the name) of record i of kind 0–8 (12-, 12-, 8- or 16-byte records, a jump table at `0x45A7B0`); else 0. From the results screen. |
| `0x15B058` | — | read | No caller: a variadic stub that returns its first argument (an emptied debug print). |
| `0x15B098` | `backend_statics` | read | The unit's static constructor and destructor (`(init, 0xFFFF)`, from `backend_statics_init` and its twin at `0x15C980`). Init: a table of 56 four-float records at `0x4A5DD0` (1.0, 0.5 and constants from gp−0x6DE8…−0x6CD8; no other reader found by `code-refs`); gp+0x1C40 −1; an object at gp+0x1C48 (`0x318000` with `0x4A0BF8`); `bolt_manager_new`; every record of the three banks with its 0x20D states (0xFFFF, 0) and no index; `rewards_table_new`; `reward_log_new`; `rules_clear`; thirteen words gp+0x1C58…+0x1CC8 (0, 0, 0, 0x101, 0x202, … 0xD0D); the stash record's states. Fini: the stash record, the rewards table, the thirty records (`charsave_delete`), the bolt manager, the gp+0x1C48 object (`0x317F88`). |
| `0x15BB90`, `0x15BCF8`, `0x15BD40`, `0x15BDA0`, `0x15C2C0`, `0x15C6E8`, `0x15C758`, `0x15C7A8`, `0x15C850`, `0x15C8A0`, `0x15C8E0`, `0x15C920` | — | read | No caller: inline copies of the interfaces' small methods. Each run starts with a singleton's delete (NewRace gp−0x1F3C, NewPlayer −0x1F30, Mission −0x1EB8, Option −0x1EE4, Network −0x1EEC, Stats −0x1F2C, BAGT −0x1EE0, Score −0x1EA8, Aggression −0x1EA4, and three mode objects −0x1E98, −0x1EC4, −0x1E9C), then editable setters (`+0x08`), base constructors (vtables `0x45AA78`, `0x45AA18`, `0x45A9E8`, `0x45A9B8`, `0x45A988`, `0x45A8F8`, `0x45A868`, `0x45A838`, `0x45A808`, `0x45A7D8`) and accessors: NewRace's live counts (`0x5355F8`–`0x535604`), `0x53560C`, the kind, mode and type bytes, `0x535608` (setting gp−0x1F38 to 1), gp−0x1F34; Mission's `+0x10`; Score's "a medal or prize pending" (`+0x10` or `+0x14`), "a rank" (`+0x18` or `+0x1C` ≥ 0) and a rank by profile; the network block's words (`0x534530`–`0x53453C`, the float `0x534540`, `0x534744`, `0x534858`, `0x53485C`), its strings (`0x534748`, `0x5347C0`, `0x534838`), the blocks `0x534860` and `0x53490C` (0xAC bytes each), the names, a 7-byte code at `0x5349D8` with its byte sum; and the options word's fields: bits 0–3, 4–7, 8–11, 12–13, 14–15, 16, 17, 18, 19, 20–21, 22–24 (the language), 25–28, 29, 30–31, the bytes `+5`, `+6`, a quick message (`strcpy`), and the commit/revert copies of the 0x288-byte block. |
| `0x15BC80`, `0x15BCA0` | — | read | No caller: `0x318210` on the gp+0x1C48 object; `0x317D10(x, that object)` returning x. |
| `0x15BD30`, `0x15BD38`, `0x15C738`, `0x15C740`, `0x15C748`, `0x15C750`, `0x15C840`, `0x15C848` | — | read | Interface methods that do nothing (the words at `0x45AA24`, `0x45AA2C`, `0x45A964`, `0x45A96C`, `0x45A934`, `0x45A93C`, `0x45A8A4`, `0x45A8AC`, in the interfaces' vtables). |
| `0x15C298` | `rules_clear` | read | The race rules and cheats (`0x5302B8`, 0x20 bytes) cleared. From `backend_statics`. |
| `0x15C3A8`, `0x15C3D8`, `0x15C408` | — | read | No caller: `strcpy` into the network block's strings `0x534748`, `0x5347C0`, `0x534838`, and their getters (the rest of the network block's accessors are in the row above). |
| `0x15C960` | `backend_statics_init` | read | The static constructor's entry (in the list at `0x43CA40`): `backend_statics(1, 0xFFFF)`. |

## What other docs have wrong

- backend.md, *Skimmed*, Network: "unpacks them into the third bank". `net_unpack_player` (`0x14E5C8`) writes into the bank of the slot it is given (0 or 1, after `charsave_reset` of that character's record); bank 2 travels only whole, in `be_net_pack` (`0x14A188`).
- backend.md, *Results and medals*: Score's `+0x18`/`+0x1C` "nothing else writes them". `score_reset` (`0x154A58`, Score's revert, `+0x14`) sets both to −1 too (and the places `+0xCC`, `+0x17C`); `be_net_unpack` runs that revert.
- backend.md, *Characters and stats*: "a table of int pairs at `0x530000`–`0x5302A4` … not traced". It is the trick table: `trick_table_rate` (`0x1505B0`, from `trick_start`) reads each pair's second word, `0x150598` the first ([tricks.md](tricks.md)).
- backend.md, *What the port reads*: "the event records' first byte" not read: it is the number of bits set in the record's mask (`mission_collectible_set`).
- backend.md, the character save's `+0xF30`–`+0xF7F` "cleared": `+0xF70` the songs bought (64 bits, 5,000 each, `reward_grant_song`), `+0xF78` the playlist, `+0xF80` a radio word (`reward_radio_mode`).
- backend.md, functions table: `0x14A078` is not "a rider's class" (it does nothing), `0x14A130` is the race position of a profile, `0x14A188`/`0x14A5E0` are the whole-state packet; `0x14DE28` is `be_reset_slot` (not the language).
- backend.md lists `0x14F9D0, 0x14FB40, 0x14FCB0` with one name in its name column, so `code-map` gives all three the name `bagt_commit`; only `0x14F9D0` is.
- tricks.md, *Grabs*: its offsets mix two bases. The record is 20 bytes at `0x45AAD8` (`+0x04` the trick id, `+0x0A` the tweaked id, `+0x0C` the Uber count, `+0x10` the list); "+0 its trick id, +6 its tweaked id, +0xC the Ubers" count from `0x45AADC`, while "+2" and "+8" (the anims) count from `0x45AAD8`.

## For the port

- **The radio's songs are per character save** (`+0xF70` bought, `+0xF78` the playlist, `+0xF80`), a song costs 5,000 (`reward_grant_song`), and `audio_race_enter` reads the playlist and the radio word. Ported: `ssx3_save::Profile::songs_owned`, `playlist`, `radio_mode`, `set_songs`, `set_radio_mode` (`messages.rs`), read by `Career::character_radio` and the radio screen, which charges `SONG_PRICE`.
- **The big challenges' bits** (`+0x118`) are read and written by the scripts on profile 0's record of rider 0's character only (`challenge_available` and the setters), whichever profile rides; the port should do the same when it ports the challenges.
- `profile_hint_flag` (`0x152458`): peak 3's mask holds event 15 (Ruthless, on peak 2) as well as peak 2's.
- `danger_level` (`0x1441B8`): an avalanche (the distance `slides_near` answers) under 1200.446 is danger 3, under 2999.697 danger 2. Nothing in the port has the DangerMan; who reads its slots is still open (scripts.md).
- `ssx3_save::Profile::collect` bounds the record (< 23); the game doesn't (unreachable with the shipped scripts).
- `newplayer_display_name`: the default names come from the language (bits 22–24): `PLAYER`, `JOUEUR`, `SPIELER`, `JUGADOR`, none for other values.

## Left

Nothing in the range is left skimmed. Open: what reads the 56-record float table `0x4A5DD0` (no `code-refs` hit beyond its writer), the gp+0x1C48 object (`0x318000`), the meaning of the options word's other fields, and the network block's fields beyond the names.
