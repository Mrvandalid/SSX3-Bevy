# Input, paths, system code and splines

Four areas of the executable read together (PLAN.md Phase A, 2026-10-06): `0x317000`–`0x31C000` (system), `0x31C000`–`0x320000` (splines, which turns out to hold MD5 and the heap as well), `0x320000`–`0x328000` (the input maps, their compiler and virtual machine, the pads, and some collision helpers at the end) and `0x268000`–`0x270000` (online events, the path manager, recorded input, snapshots and replays). What decides behaviour is read in full: the random number generators, the allocator, the pad, the input maps and the path queries. Library-like families (the string class, dlmalloc, MD5, the online events, the replay) are skimmed.

## Random numbers

**There are three generators of one algorithm, and only one of them is deterministic.** Each is a 24-byte state of six u32 words, x0…x5.

| State | Draw | Seeded | Used by |
|---|---|---|---|
| `0x4FEA30` | `rand` (`0x317538`) | never: the static constructor (`0x320018`) copies the default state (`0x48D620`) in at boot; only restored (below) | **the game**: crashes and knocks (`rider_hit_wall`, `rider_knock`, `rider_bump`), the AI (`ai_air`, `ai_fall`, `ai_gate`, `ai_plan_jump`, `ai_sloppy`, `ai_may_uber`, `ai_may_tweak`, `ai_may_grab`, `ai_pick_grab`, `ai_block`, `0x10D410`), the rail glances (`0x115D48`), `state_ride_input`, `air_touchdown`, `anim_pick_variant`, `0x12B420`; and through `rand_range` the script native `native_random`, `AnimObject`'s construction, the spline modifier (`0x358F28`) and `0x137138` |
| `0x4FEA18` | `rand_clock` (`0x317518`) | once, in `system_init`, from the console's clock | cosmetic and set-up: the camera's shake and jitter, rewards, the HUD and front end, the crowd, snow, splashes, emitters, flags, `meshanim_scatter`, `slide_precompute`, the race RNG's seed (99 calls in 34 functions) |
| `0x4C8F48` | `0x237BB0` | each race, at the GameModule's load (`0x22EFE0`), from `rand_clock()`; online, from `rand()` after the sync (`0x257F20`) | the race's set-up: `newrace_ai_score`, the AI riders' picks (`0x23A3C8`), `0x23C648` |

(The effects keep a fourth, unrelated one: a float stepped as bits × 0x18FCD + 0xE9507C, [effects.md](effects.md).)

**The step** (`rand_next`, `0x317730`; the function Ghidra made runs on to `0x317A44`, but the step ends at `0x31780C`). All arithmetic on u32, wrapping:
1. s4 = x5 + x4, with c = 1 when the sum carried (s4 < x5).
2. s3 = s4 + x3 + c, then c = (s3 < x3) with x3 the old value; likewise s2 = s3 + x2 + c, c = (s2 < x2); s1 = s2 + x1 + c, c = (s1 < x1); s0 = s1 + x0 + c. The carry test is the game's, not an exact one: when the two other terms add to exactly 2^32 the sum equals the old word and no carry is passed. A port must test it the same way.
3. Store x4…x0 = s4…s0.
4. Then a counter: x5 += 1; if it wrapped to 0, x4 += 1; if that wrapped, x3 += 1, then x2, then x1; if x1 wrapped too, x0 += 1.
5. Return x0.

**The seed** (`rand_seed`, `0x317680`, `(state, s)`): x0 = s + 0xF22D0E56, then each next word adds a constant to the one before: x1 = x0 + 0x96041893, x2 = x1 + 0x3DF3B646, x3 = x2 + 0x40DDE76D, x4 = x3 + 0x97327AE1, x5 = x4 + 0xD1A9FBE7 (64-bit adds in the code, of which only the low words are kept, so plain wrapping u32 adds). **The default state at `0x48D620` is `rand_seed(0)`**: F22D0E56 883126E9 C624DD2F 0702C49C 9E353F7D 6FDF3B64. By this reading its first four draws are 559A51ED, 274EA7F5, E827F7E0, 76B65632 (a test vector for the port, `ssx3_script::rand`, still to be checked against PCSX2 right after boot). The port keeps one: the scripts' start scripts draw from it first, then the race carries it and lends it to the scripts for each call (`Scripts::with_rand`), `native_random` being `rand_range(lo, hi)` (`0x3032C0`).

**The clock seed** (`rand_clock_seed`, `0x3174F0`, called once from `system_init` at `0x31A95C`): `sceCdReadClock` (`0x402110`, its debug strings "Libcdvd call Clock read") fills 8 bytes (status, second, minute, hour, pad, day, month, year, BCD); the seed is word 0 XOR (word 1 << 3) (`0x31A950`–`0x31A960`), and `rand_clock_seed(s)` is `rand_seed(0x4FEA18, s)`. Ported (2026-10-09): `ssx3_script::rand::clock_seed`, and in `ssx3-game` one `RandClock` resource (`rand_clock.rs`, seeded at start from the computer's clock, UTC) that every port user of `rand_clock` draws from: the camera's shake, the lightning, the lens and air snow, the HUD's Uber hint, and the sound object's `sound_rand` users ([sound.md](sound.md)).

**The floating point rounds toward zero.** The EE's FPU has no other mode (PCSX2 keeps it, "Chop/Zero"), nor have the VUs, so every product and sum is cut toward zero. Where an outcome hangs on the last bits (a huge random number packed into a 6-bit field, `ai_gate`) the port rounds the same way (`ssx3_rider::fpu`); elsewhere it rounds to nearest, a difference of a bit or so per operation.

**The arithmetic the traces were recorded in** (PCSX2 2.8.2's recompilers, its defaults: `FPU.Roundmode = 3`, `FPUDiv.Roundmode = 0`, `VU0.Roundmode = 3`, denormals flushed; settled bit by bit on `det-d.csv`, 2026-10-14, [traces.md](../traces.md) *Bit by bit*):
- the EE's `add.s`/`sub.s` align the operands as the hardware does, without guard bits: the smaller one's low (exponent difference − 1) bits are cleared first (or all but its sign 25 binades down), then the exact sum is cut toward zero (`fpu::fadd`, `fsub`; with it rider 1's ground normals one step from the game's rows 182–420 fell from 172 rows apart to 62, and with nearest division to 32);
- the EE's `div.s` and `sqrt.s` round to nearest (`fpu::fdiv`, `fsqrt`); `mul.s` cuts toward zero (`fpu::mul`);
- the VU0's macro ops (`vadd`, `vmul`, the accumulator's `vmadd`… each a product then a sum, not fused) cut toward zero with no alignment loss (`fpu::add`, `add3`, `dot3`…), and so do `vsqrt`, `vdiv` and `vrsqrt` (a root, then a quotient: `fpu::vsqrt`, `vrecip`, `vrsqrt`); a dot product sums x + y, then z, then w;
- the R5900's `sqrt.s fd, ft` takes its operand from the ft field (bits 20–16), not fs: a disassembler reading MIPS's field reads the wrong register.
A double's sum loses an operand 30 binades below the other, where single precision cut toward zero still steps down (1 − 7·10⁻²⁵ is 0.99999994): `fpu::add` keeps the double sum's error to cut exactly.

**Helpers:** `rand_range(lo, hi)` (`0x317558`) takes the low 23 bits of `rand()` as the mantissa of a float in [1, 2), subtracts 1 and returns lo + (hi − lo) × that; `rand_around(c, r)` (`0x3175B8`) is c + r × `rand_range(−1, 1)`. `rand_save(buf)` and `rand_restore(buf)` (`0x317608`, `0x317630`) copy the game's state out and in; `rand_default_state(buf)` (`0x317658`) copies the default.

**Where the game's state changes besides drawing:** `rand_restore` from the snapshot restore (`0x26D918`, ending a replay or a playback: the state goes back to what `snapshot_save` stored), from `playback_start` (`0x26C970`: the state stored in the recording at `+0x1C214`), and online (`0x257F20`: `+0xD4` holds the host's own state on the host, saved there by `rand_save`, and on the client the host's state received in the handshake; both consoles restore it, so their generators match, and one `rand()` then seeds the race generator; [network.md](network.md)). **Nothing re-seeds it offline: the state at a race's start is `rand_seed(0)` advanced by every draw since power-on**, so a trace must read the six words at `0x4FEA30` from PCSX2 at the start and give them to the port.

## Memory

**`mem_alloc(size, tag, flags, from_top)`** (`0x317A98`; `mem_alloc_array` `0x317B58` is the same call; `mem_new_default`/`mem_new_array_default`, `0x317A48`/`0x317A70`, are `operator new` with the tag "default" and the flags at gp+0xDAC). **The tag is not used**: it is the debug build's name for the block (and our best name for the object). The alignment is 16 (8 for blocks under 16 bytes), 128 with flag 0x400, or 4 << n when the flags' bits 24–27 hold n ≥ 1 (0x1000000 → 8, 0x4000000 → 64: the pads' DMA buffers). Under the mutex `0x538500`, `mem_alloc_locked` (`0x3197B8`):
- a block of 1–512 bytes not asked from the top goes to **the pools** (`mem_pool_alloc`, `0x319B70`): the size (at least the alignment, rounded to 4) picks one of seven free lists of 8, 16, 32, 64, 128, 256 and 512-byte blocks (256, 512, 768, 3,200, 1,200, 512 and 256 blocks, made by `mem_pools_init`, `0x319A48`, tags `m_container8`…). An empty pool passes the request to the next size; past 512, or before the pools exist, to the heap;
- anything else goes to **the heap**, a dlmalloc instance at `0x4FEC50` (`0x31FB20` → `dl_memalign`, or `0x31FB40` → `0x31EFB0` from the top);
- flag bit 31 clears the block.

`mem_free` and `mem_free_array` (`0x317B78`, `0x317BC0`) lock the same mutex; `mem_free_locked` (`0x319870`) gives a pool's block back to its free list (`mem_pool_free`, by address range) and anything else to dlmalloc. `0x319900` ("resizeBlock") is a realloc.

**Strings** (`0x317CF0`–`0x3192A0`): a reference-counted string class (one word, the characters; before them a 12-byte header: references (−1 locked), length, capacity; the shared empty string at `0x48D644`, gp+0xDB8; buffers tagged "cStringData"): copy, allocate, release, copy-on-write, reserve, assign, concatenate, append, format, compare, case changes and substrings.

**File helpers:** `file_exists(path)`, `file_size(path)` (`0x317C60`, `0x317C88`, through `0x3DE020`).

## The pad

**Devices.** `ps2pad_create_all` (`0x326828`, from `padcache_new` asking for 4) makes at most **two** `PS2Pad` objects (0x180 bytes, 64-aligned; vtable `0x48DDF8`: `+0x0C` destroy `0x326918`, which closes the port; `+0x14` read `ps2pad_read`; `+0x1C` motor count, 2; `+0x24` `ps2pad_set_motor`), for ports 0 and 1, slot 0. The base class (vtable `0x48DE28`) has no motors.

**Reading** (`ps2pad_read`, `0x326978`, for each device into its slot of the pad cache, [main.md](main.md)): a libpad state machine (`+0x48`): open the port; find the pad's mode; on a DualShock set analog mode and lock it (`+0x58` analog); if the pad has pressure-sensitive buttons enter pressure mode (`+0x54`, once five requests in a row report complete); align the actuators; then state 10, ready, where `scePadRead` gives the 20-byte buffer. A failed read or a lost pad goes back to the start. Ready, it writes **24 values** and returns 24 (0 otherwise; the count is what the input maps see):

| Value | Name in `INPUT.MAP` | Source |
|---|---|---|
| 0–3 | Select, Start, L3, R3 | digital, 0 or 1 |
| 4–7 | DPadR, DPadL, DPadU, DPadD | digital; **in pressure mode the pressure byte / 255** |
| 8–11 | Triangle, Circle, Cross, Square | likewise |
| 12–15 | L1, R1, L2, R2 | likewise |
| 16–19 | RStickL, RStickR, RStickU, RStickD | the right stick |
| 20–23 | LStickL, LStickR, LStickU, LStickD | the left stick |

**The sticks:** each axis byte v (0–255, 128 centred; up and left are small) gives two values, one per direction: (79 − v) × 255 / 79 and (v − 176) × 255 / 79, integer division, each at least 0, then × 1/255. **The dead zone is 80–175** (centre ± 48), and each direction reaches 1.0 at the end of its 80 steps. Without analog mode the sticks are 0. So an analog control such as `Turn` is in [−1, 1] with the dead zone built in; `player_make_input` then packs it × 31 into the 6-bit fields the rider reads ([tricks.md](tricks.md)).

**Vibration** (`ps2pad_set_motor(motor, strength)`): motor 1 is the small motor, on when the strength isn't 0 (`+0x30`); motor 0 the big one, 0 for 0, else round down(strength × 205 + 50) kept to 50–255 (`+0x38`). The read sends them (`scePadSetActDirect`) when either changed. `pad_stop_motors` (`0x3267B8`) sets a device's motors to 0, and `padcache_stop_motors` (`0x3265A8`) every device's (from `gamemodule_tick` and the memory card's `0x244A20`). Each player's controller keeps its pad device at `machine+0xDF4` (set in `0x1298E0`), and `0x1278E8` steps the rumble object at `machine+0xDFC` (`0x125B18`, not read) when the player's vibration option is on.

## The input maps

**The objects** (built in `0x228318`, the game manager's set-up):
- **The button states** (`InputPad`, 0x2A4 bytes, the manager's `+0xA8`/`+0xAC`): a count, then 24 records of 28 bytes: `+0x00` the value, `+0x04` pressed, `+0x08` released, `+0x0C` held, `+0x10` repeat, `+0x14` the repeat counter, `+0x18` the debounce counter.
- **The compiled maps** (`InputMapTable`, 0x18 bytes): `+0x00` the action count (205), `+0x04` each action's offset into the code (−1 none), `+0x08` the parser while building, `+0x0C`/`+0x10` capacity and length, `+0x14` the code (u32 words). Two are built: the manager's `+0xB8` from `data/config/input.map` and `+0xBC` from `data/config/input2.map`.
- **The inputs** (`cInput`, 8 bytes, `+0xB0`/`+0xB4`): a button-state block and a compiled map. Each player's gets the map of its controller configuration (`0x1298E0`: the back end's interface 1, `0x147618`); online, the input comes through `InputSync` instead.

**Each tick** `game_tick_due` hands each pad's sample (`padcache_count`, `padcache_values`) to **`inputpad_update`** (`0x320D60`; also from `0x2378A0` and the playback, below). New records (when the count grew) are cleared; the count becomes the sample's. For each button:
- the value is stored as it is;
- **edges are debounced**: for 3 ticks after an edge none is seen (pressed and released 0, the counter counts up to 3); after that, if (value > 0) differs from held, held takes it, pressed or released is 1 for this tick, and the counter restarts. So `.held` is not the raw button: it stays on for at least 4 ticks after a press, and a release and re-press inside the 3 blocked ticks are not seen at all;
- **repeat**: while held, it fires on the first tick, then 24 ticks later, then every 12; released, it is 0 and its counter 0.

**Asking for an action** (by index; the indices are in [tricks.md](tricks.md) and below): `input_value(input, i)` (`0x3206B8`, a float) and `input_test(input, i)` (`0x320710`, value ≠ 0) run the action's code (`inputmap_value`/`inputmap_test`, `0x320A70`/`0x320BD0`) in a fresh machine; `input_value_args`/`input_test_args` (`0x3206E0`, `0x320738`) also pass up to eight parameters and a default modifier (no direct callers).

**The machine** (`inputvm_run`, `0x324F18`, a 400-byte frame: `+0x00` the default modifier, 0, `+0x04` the button states, `+0x08` 64 registers, `+0x10C` the parameters). An instruction word: bits 0–5 the opcode, 6–11 the destination register, 12–21 operand A, 22–31 operand B. An operand (`inputvm_operand`, `0x324D28`) is a register (0–63), a parameter (64–95: 64 `padtype`, always 0; 65–72 `arg0`–`arg7`; 73–95 `config0`–`config22`, never set by any caller), or a button (96 + 6 × button + modifier, button < 154): modifier 0 the value, 1 held, 2 pressed, 3 released, 4 repeat, 5 the frame's default (0 here); a button beyond the sample's count reads 0. The opcodes:

| Op | | Op | |
|---|---|---|---|
| 0 | load the next word (a float) | 16, 17 | max, min |
| 1 | move A | 18 | pow (exp(log A × B)) |
| 2 | if A (bits 6–15) is 0, skip forward by the word's top 16 bits | 19 | atan2(A, B): ±π/2 when B is 0, 0 when both are; atan(A/B) ± π when B < 0 |
| 3 | skip forward by the top 16 bits | 20–24 | atan, sin, cos, exp, log |
| 4, 5 | or, and (1 or 0) | 25–28 | floor, ceil, abs, sqrt |
| 6–11 | A > B, ≥, <, ≤, =, ≠ (1 or 0) | 29 | minradian: A − round(A / 2π) × 2π |
| 12–15 | +, −, ×, / | 30, 31 | negate; not (1 when A is 0) |
| 32 | end: return register 0 | | |

**The language** (`inputlex_next` `0x3215B8`, the parser `0x320EF0`–`0x323E60`, the code generator `0x324140`). The file is preprocessed first (`preproc_file`, `0x325A10`: comments stripped, `#include`, line markers). Statements are `name = expression ;`; a name may not be a button name, a parameter name or one already defined, and a statement with an error is dropped (up to 512 names). Names, keywords and modifiers compare **without case** (so `LstickD` in `EditorModeDown` is `LStickD`). Numbers start with a digit, may have a fraction and an exponent, and may end in `f`. Precedence, lowest first: `?:` (right to left), `||`, `&&`, comparisons, `+ −`, `* /`, unary `− ! +`, primaries: a number, `( )`, `ButtonN` with an optional `.value`/`.held`/`.pressed`/`.released`/`.repeat`, a parameter, a defined name with an optional modifier, and the functions `max min pow atan2` (two arguments), `atan sin cos exp log floor ceil abs sqrt minradian` (one). Constants fold as the tree is built. **A reference is inlined**, and its modifier replaces the default of every button inside that has none: `Cross.pressed` with `Cross = Button10` is button 10's pressed flag; a bare `Cross` is its value. Short-circuit operators are not: both sides are evaluated into registers, and `||`/`&&` only make 0 or 1 of them.

**Building** (`input_map_names`, `0x226BA8`, called once per file): the file preprocessed, `inputmap_init` (205 actions), `inputmap_parse`, then `inputmap_compile_action(map, i, name)` (`0x3208E0`) for each of the 205 game names, which records the offset and appends the name's code and an end; `inputmap_finish` (`0x3209D8`) frees the parser and trims the code. **A name missing from the file is a latent bug:** `inputcode_compile_name` (`0x324070`) prints "unknown identifier" and returns −1, which `inputmap_compile_action` adds to the code length, so the next action overwrites the previous action's end. Both retail files define all 205, so it never happens.

**The two files** differ only in the riding actions: configuration 2 (`INPUT2.MAP`) has `PrewindTurn` 0, `PrewindSpin`/`PrewindFlip` = `Turn`/`Tilt` (the stick or the D-pad), `RailBalance` = `Turn` unless Cross, `HandplantBalance` = `Turn`, **`LateSpin` = Cross** (0 in `INPUT.MAP`), `RailSpin` = `Tilt` unless |`Tilt`| < 0.5 or |`Turn`| > 0.2, `Spin` and `Flip` 0, `AirAdjRotLR`/`FB` = `Turn`/`Tilt`, `Handplant` = Triangle, and an extra `LookBack` = Circle (not one of the 205). Both have `MenuRight = MAX(DPadR, LStickL)`: menu right on the stick pushed left, a slip in the data the port should keep.

**The actions after 46** (0–46 in [tricks.md](tricks.md)): 47–59 the manual camera (`CameraActivate`, `CameraTurn`, `CameraPitch`, `CameraMove`, `CameraStrafe`, `CameraBoost`, `CameraInGameTurn`, `CameraInGamePitch`, `CameraInGameZoom`, `CameraInGameNext`, `CameraNextStatCam`, `CameraPrevStatCam`, `CameraGoToStatCam`); 60–67 `MenuButton`, `MenuKey`, `MenuLeft`, `MenuRight`, `MenuUp`, `MenuDown`, `MenuLeftShift`, `MenuRightShift`; 68–85 the editor (`EditorHelp` … `EditorTeleportAI`); 86–90 the path editor (`PEAddEvent`, `PEStartPath`, `PEMoveNode`, `PEDeleteNode`, `PEWaitForNoInput`); 91–100 the collision viewer (`CV…`); 101 `FEAdvance`; 102–110 `ReplayExit`, `ReplayPlay`, `ReplayFForward`, `ReplayFBackward`, `ReplayStepForward`, `ReplayStepSlow`, `ReplayCycleCamera`, `ReplayDebugLoad`, `ReplayDebugSave`; 111 `NISSkip`; 112–158 the UI (`UIStart`, `UISelect`, `UIUp`/`Down`/`Left`/`Right`, the same with 2 on the right stick, `UINext`, `UIPrevious`, `UIOption`, `UIMisc`, the four shifts pressed and held, the cheat entry `UICheatMode` … `UICheatAnyKey`, `UICamZoom`, `UICamRotate`, `UICamPan`, then held and released forms); 159 `ScriptMenuKey`; 160–179 the script camera editor (`ScriptEdit…`); 180 `ScreenCapture`, 181 `VideoCapture`, 182 `NetRiderAnalyzerToggle`, 183 `MemCardKey`, 184–186 `TestCameraFB`, `TestCameraLR`, `TestCameraOnOff`; 187–194 the chase camera (`ChaseCamZoom`, `ChaseCamLR`, `ChaseCam`, `ChaseManualCam…`); 195 `TestTerrainType`; 196–199 `MissionDebugPlay`, `MissionDebugPreview`, `MissionDebugRecord`, `MissionDebugAnyPressed`; 200 `VoipOnOff`; 201 `ConsoleReset`; 202–204 `ReplayMenuUp`, `ReplayMenuDown`, `ReplayTimeLine`. Their bindings are the file's own lines (`DATA/CONFIG/INPUT.MAP`, plain text): the menus and UI on the D-pad and left stick with `.repeat`, Cross or Start to accept, Triangle back; the in-race camera on the right stick, the D-pad zoom and R3 next.

## The paths

**The path manager** (the global `0x4D2DA0`):

| Field | |
|---|---|
| `+0x00`, `+0x04` | the start records' count and records (in the block's data) |
| `+0x08`, `+0x0C` | the AI paths' count and paths (0x40 each, vtable `0x480DE8`) |
| `+0x10`, `+0x14` | the race pieces' count and pieces (0x3C each, "TrackPaths", vtable `0x480DB8`) |
| `+0x18`… | the timed checkpoints: (seconds, distance to the finish) pairs from the block's third table (at most six fit; `track_project` walks them, [gameflow-2.md](gameflow-2.md)) |
| `+0x48`, `+0x4C` | the block's data; loaded (and owned) |

**Which block** (`0x12A340`, the streaming callback for a location's path blocks, ids 0–2): on locations 17–21, id 1 is taken when the byte `0x535610` is 5 or `0x535612` is 11, and id 2 when `0x535610` is 6; everywhere else id 0; nothing past location 21. The manager is freed (`pathman_free`, `0x26AC28`) and parsed in place from the block (`0x26AA98` → `pathman_parse`, `0x26AB18`), and each rider's paths restart (`rider_paths_start`). This answers which of the three blocks ([world.md](../formats/world.md) §7) a race uses.

**Parsing** (`pathman_parse`): the magic word, then the AI paths (`paths_read`, [ai.md](ai.md)), the race pieces (`track_paths_read`, `0x26B038`: each a path whose header item 0 is its distance to the finish, `+0x38`), the checkpoint pairs (`pathman_read_checkpoints`, `0x26B500`: each record a float then a word), and the start records (`pathman_read_starts`, `0x26B5A8`: records of 0x28 bytes used in place: `+0x00` an id, `+0x04` a kind (file −1, 0, 1 → 0, 1, 2), `+0x08` a position, `+0x14` a vector, `+0x20` and `+0x24` a race piece and an AI path, their indices replaced by pointers). The AI path's own header items: type 100 into `+0x38` (default 46), type 101 into `+0x3C` (default 1).

**Queries** (all on a path's steps, each a direction unit in x and y, its z the rise per unit run, and a length in the ground plane, so distances along a path are horizontal):
- **`path_project(path, point, out, off, flat)`** (`0x26A150`): over every segment, the point's projection clamped to the segment; the nearest (strictly) wins, in 3D or, with `flat`, in x and y. It returns the distance along the path and gives the point; **the distance off the path is always measured in x and y**, even in 3D.
- **`path_project_cached(path, point, out, off, cache, flat)`** (`0x26A360`): the same with a cache (`+0x00` the segment's start point, `+0x10` its distance along, `+0x14` its index, −1 none). With a cache it starts at the cached segment, stops as soon as a new best projection falls inside its segment (not clamped), and gives up on segments starting more than 3,000 cm beyond the cached distance; without one it scans the whole path. The cache follows the best segment. In the flat mode each step's projection is o.x d.x + o.y d.y (`mul.s`, `add.s`), held to [0, length] (`min.s`), its point the step's start + d × that (`vmulx`, `vadd`), the distance² e.x² + e.y²; the step's start is carried from the path's start by `vadd`s of d × length and its distance by `add.s`; the distance off returned is `sqrt.s` of the best distance² (transcribed op by op 2026-10-14: `line::Line::from_steps`, `project_steps`). (The AI and the player's tracking use it each tick, [ai.md](ai.md).)
- `path_point_at(out, path, distance, &inside)` (`0x26A848`): the point at a distance along: from the start, each step's length taken off the distance (`sub.s`) until one holds what is left, then that step's start + d × it; past the end, the end, with `inside` 0 (`Line::point_at`). `path_dir_at` (`0x26A5E0`): the direction of the segment holding a distance (the last beyond the end). `path_length` (`0x26A970`): the sum of the lengths.
- `path_box_distance(path, point)` (`0x26A6D8`): the largest of the three axis distances from the point to the path's box, 0 inside.
- **`paths_near(manager, point, out, max, open_only)`** (`0x26ACE0`): first every path whose box holds the point, in order, up to `max`; then the rest by box distance, nearest first (ties to the lower index). With `open_only`, paths whose `+0x3C` is 0 count as infinitely far (1e37), and so do paths already taken: when the open ones run out the list is filled anyway, and as ties go to the lower index the same path can come back more than once. `ai_choose_path` asks for all paths; `rider_path_update` asks through `0x26ACC0` for open ones only. `track_paths_near` (`0x26AEA0`) does the same over the race pieces.
- **`path_place_point(out, path, &d)`** (`0x269C40`, three times in `rider_path_update`): where to put a rider back on its path. From d, a = b = d + 50 cm; over the events covering d: a jump (file type 110) sets a = max(a, its end), a type-100 event b = min(b, its start), a type-102 event b = max(b, its end). Then d = a if b equals d, else b, and the point at d. So a reset point is 50 cm on, pulled back to the start of a type-100 event and pushed past the end of a type-102. The test is against d, not d + 50, so the jump's end only counts when a type-100 event starts exactly at d: in practice jumps are ignored. A second function at `0x269D28` (no caller) says whether no type-101 event covers a distance.
- `path_start_event(path)` (`0x269E60`): the start of the first event of file type 0, or −1 (used to place riders on a race piece).
- The race piece's own queries take distances from the finish: its event query and junction check (`0x269DB8`, `0x269DE0`) turn them into distances along (the piece's `+0x38` minus them) before the common ones (`path_events_in`, `path_junction_in`).
- The start records: `pathman_find_start(manager, kind, id)` (`0x26B308`: that record, or the first), `0x26B2C0` (whether it exists), `pathman_nearest_open_start(manager, point)` (`0x26B3A8`: of the kind-2 records with an id the back end says is available (interface 10, `0x1546A0`), the nearest's id, or −1; from the front end's `0x208838`).

## Recorded input: the playback manager

`PlaybackMan` (`playbackman_new`, `0x26C180`, built by the GameModule's load) is **a mission recorder for development**: it records a player's button states each tick and plays them back, from `data/missions/playback.big`, **which is not on the disc**, so in retail it never plays. Its own `cInputPad` (0x2A4) and `cInput` take the player's compiled map. The frame data (`0x1C22C` bytes, "CurrentFrame", header `0xDBAC0101`, room 0x1C200; `+0x08` the position, `+0x0C` the length, the frames from `+0x10`; `+0x1C210` the rider and `+0x1C214` a saved `rand` state). Each tick (`playback_input_tick`, `0x26CB78`), mode 3 records a byte for the button count and a byte per button (value × 255, truncated) and feeds the quantised values to `inputpad_update`; mode 1 plays them back the same way. `playback_start` (`0x26C970`) resets the rider, saves a snapshot, restores the recording's `rand` state and starts mode 1; stopping (`0x26CA48`) restores the snapshot. The `MissionDebug…` actions drive it.

## Snapshots and replays

`snapshot_save` (`0x26D540`, through a stream's write method) writes the `rand` state (24 bytes), two globals (gp+0x2B08, gp+0x2B0C), the back end (`be_save`), the GameModule's and the riders' managers' state, the slides (`slides_save_state`), the scripts (`0x30B838`), `0x229E10`, `0x343C70` and `0x357770` (on objects at gp−0x6F0, gp+0xF18, gp+0xF50: probably the crowd, the 3D crowds and the multi-particles), the world objects (`0x26D6B0`, `0x26D7B0`, by the object manager's groups) and `0x103480`. The restore (`0x26D918`) reads the same back, rejoins the objects to their groups and restarts the WorldPainter's queries. The replay (`0x26E7E0`–`0x26FFA8`: frame blocks in intrusive lists, "ReplayCache", camera switching, the replay buttons, `0x26FFA8` whether the world is frozen by the replay's state, of 16) is skimmed only.

## System

- **The platform's jobs and the game manager's base** (`0x317030`–`0x317248`): a callback and its argument on the platform object (base `0x317180`, vtable `0x48D5A0`), started and run through its vtable (`+0x6C`, `+0x74`); the manager's platform (gp+0x2AF4 `+0x08`).
- **The ease** (`0x317258`–`0x317328`, the mode switch's fade, [main.md](main.md)): an exponential approach to a target: rate −1.5 / (time × (target − old target) × 0.01), the value target + offset × exp(rate × ticks since set).
- **Hashes:** `name_hash` (`0x317398`, with `0x317340`): the PJW-style hash in [lui.md](../formats/lui.md). MD5 (`md5_init`/`md5_update`/`md5_final`, `0x31CE30`–`0x31CF98`, the transform `0x31BE18` unrolled), with helpers giving a string's first 8 or all 16 digest bytes (`0x3173B8`, `0x317438`; no callers).
- **IOP modules** (`0x319338`–`0x319658`): the modules' folder (`%sDATA\MODULES\` under `cdrom0:\`), loading an IRX (`0x319440`, 20 callers: `SIO2MAN`, `PADMAN`, `LIBSD`, `SNDDRV`, `MSIFRPC` …), the network adaptor (`dev9`, `HWFLAG`) and DNAS (`DNAS271.IMG`).
- **The platform object's methods** (`PS2ExecutionMan`, vtable `0x48D4D8`): `+0x1C` stop `0x31A3F8`, `+0x4C` load a mode `0x31A7A0` (handed to the loader thread `0x31A728` through a semaphore), `+0x54` loaded `0x31A7C8`, `+0x6C`/`+0x74` jobs `0x31A5F8`/`0x31A5D8`, and a disc-tray watch (`0x31A7E8`, gp+0xDF8). The rest is in [main.md](main.md).
- **Maths:** 2 × 2 and 3 × 3 determinants and the 4 × 4 inverse (`0x31AB50`–`0x31B190`, the inverse used once by the GameModule's draw); a matrix to a quaternion (`0x31B210`); `quat_rotate_between(q, a, b)` (`0x31B5F8`, `air_orient`): the rotation turning unit vector a onto b (axis a × b, angle asin |a × b|, or π minus it when a · b < 0) applied to q; `0x31B778` a weighted quaternion blend (`rider_leg_ik`); sin `0x31BA28`, cos `0x31BB08`, `math_atan` `0x31BCF0` (polynomials on gp-relative constants).

## Splines

The cubic splines are read ([camera.md](camera.md): `spline_init`, `spline_init_clamped`, `spline_add`, `spline_solve`, `spline_eval`, `spline_segment`). The object: a word of flags (bit 1 allocated, bits 3–10 the point count, bits 11–18 the capacity − 1), `+0x04` the last x, `+0x08` the points (20 bytes each, "cCSICubicSpline", by `spline_alloc`, `0x31D128`; `spline_free` `0x31D258`). **There is no arc length** in the spline code: the camera measures its curve with 100 chords itself. `0x31DBA8` evaluates a spline at 100 points and discards them (a stripped debug dump). The rest of the range is not splines: dlmalloc (`0x31DCA0`–`0x31FB88`) and the pools' free lists (`0x31FBB0`–`0x31FFF8`).

## Corrections to other files

- [tricks.md](tricks.md): `LateSpin` is Cross in `INPUT2.MAP` (0 only in `INPUT.MAP`); in configuration 2 `Spin` and `Flip` are 0 and the stick works through `PrewindSpin`/`PrewindFlip` and `RailSpin`. Its "small expression interpreter" is a compiled bytecode machine (above), and `.held` is debounced, not the raw button.
- [main.md](main.md): the manager's `+0xA8`/`+0xAC` are button-state blocks; the players' inputs are `+0xB0`/`+0xB4` and the compiled maps `+0xB8`/`+0xBC`. The pad cache asks for four devices but gets at most two.
- [camera.md](camera.md): the jitter's and shake's "`rand`, `0x317518`" is `rand_clock`, seeded from the clock, not the game's `rand` (`0x317538`): they are not reproducible.
- [ai.md](ai.md): the path block is [world.md](../formats/world.md) §7, not §6.
- [README.md](README.md), areas: `0x31C000`–`0x320000` holds MD5, the splines (`0x31D070`–`0x31DCA0`) and the heap; `0x3272D8`–`0x328000` is collision (the patch grid cache, sphere-tree tests and drawing, the octree cell test, the rail grid), not input. "Allocation tags" are ignored by the retail allocator.

## Open questions

- The rumble model (`0x125B18`, `machine+0xDFC`) and what drives it.
- The AI path's header items 100 (`+0x38`, default 46) and 101 (`+0x3C`, the flag `paths_near` can require): what sets 101 to 0 in the data.
- The pairs table (`+0x18`) and its users; the third path class (vtable `0x480E18`, empty methods).
- The code generator's register allocation (`0x324990`, `0x324BA0`) is skimmed; it can't change a result.
- The replay and the online events are skimmed.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x317030`, `0x317050`, `0x317128`, `0x317180`, `0x3171A0`, `0x3171D0`, `0x317248` | `game_job_start`, `game_job_run`, `game_platform_destroy`, `exec_base_init`, `exec_job_start`, `exec_job_run`, `game_platform` | skim | The platform's job callback; the base platform object; the manager's platform. |
| `0x317258`, `0x317278`, `0x3172C8`, `0x317328` | `ease_init`, `ease_set_target`, `ease_update`, `ease_reset` | read | The exponential ease (above); reset puts value and target at 100. |
| `0x317398` | `name_hash` | read | The string hash (`0x317340` into a word). |
| `0x3173B8`–`0x3174C0` (4) | — | skim | A string's MD5, first 8 or 16 bytes; no callers. |
| `0x3174F0` | `rand_clock_seed` | ported | Seeds `rand_clock`'s state with the clock (above). |
| `0x317518` | `rand_clock` | ported | A draw from the clock-seeded state `0x4FEA18` (`ssx3-game`'s `RandClock`). |
| `0x317538` | `rand` | read | A draw from the game's state `0x4FEA30`. |
| `0x317558` | `rand_range` | read | lo + (hi − lo) × [0, 1) from `rand`'s low 23 bits. |
| `0x3175B8` | `rand_around` | read | c + r × `rand_range(−1, 1)`. |
| `0x317608`, `0x317630` | `rand_save`, `rand_restore` | read | The game's state out, in (24 bytes). |
| `0x317658` | `rand_default_state` | read | Copies `rand_seed(0)`'s state (`0x48D620`). |
| `0x317680` | `rand_seed` | read | The seed (above). |
| `0x317730` | `rand_next` | read | The step (above); Ghidra's function also covers unreferenced helpers to `0x317A44` (a min/max tracker, VU0 vector code, a flag at gp+0xDA8). |
| `0x317A48`, `0x317A70` | `mem_new_default`, `mem_new_array_default` | read | `operator new`, `new[]`: tag "default". |
| `0x317A98` | `mem_alloc` | read | Alignment from the flags, the mutex, `mem_alloc_locked`. |
| `0x317B58`, `0x317B78`, `0x317BC0` | `mem_alloc_array`, `mem_free`, `mem_free_array` | read | The same allocation; frees under the mutex. |
| `0x317C08`, `0x317C40` | — | skim | Takes and drops the mutex; the heap's statistics (`0x3199F0`). |
| `0x317C60`, `0x317C88`, `0x317CC0`, `0x317CE8` | `file_exists`, `file_size` | skim | A file's existence and size (`0x3DE020`); an empty stub. |
| `0x317CF0`–`0x3192A0` (46) | — | skim | The reference-counted string class (above): `0x317D10` copy, `0x317D68` allocate, `0x317DE0` release, `0x317E48` unshare, `0x317EB0` reserve, `0x317F88` destroy (161 callers), `0x318000` from a C string, `0x318210` assign a C string (83), `0x318170` assign, `0x3182F0`–`0x3183F8` concatenations, `0x318558`–`0x3186C8` appends, `0x3186F8`/`0x318EE8` formatting, `0x318940`–`0x318A10` comparisons, `0x318A50`–`0x318B90` in-place changes, `0x318CB8`–`0x318E98` substrings. |
| `0x319338`–`0x319658` (11) | — | skim | IOP modules, the network adaptor and DNAS (above); `0x319440` loads an IRX from the modules' folder (`0x319388`, `0x3193B8` build the path). |
| `0x3196F8`, `0x319758` | — | skim | The heap's statistics; its creation (`0x31FA28`) and the pools (`mem_pools_init`). |
| `0x3197B8` | `mem_alloc_locked` | read | Pools for 1–512 bytes, else dlmalloc; flag bit 31 clears. |
| `0x319870` | `mem_free_locked` | read | Back to its pool, or to dlmalloc. |
| `0x3198C0`–`0x319A40` (5) | — | skim | A block's size; `resizeBlock` (realloc); statistics; two empty stubs. |
| `0x319A48` | `mem_pools_init` | read | The seven pools (sizes and counts above). |
| `0x319B70` | `mem_pool_alloc` | read | The pool by size, overflowing upward, then the heap. |
| `0x319C90`, `0x319DB0`, `0x319E58`, `0x319F28` | `mem_pool_free` | skim | A pool block back by address; whether an address is in a pool; a block's size; the pools' counts. |
| `0x319F90`, `0x31A030`, `0x31A0E8`, `0x31A1B8` | — | skim | VU0 context save and restore ([main.md](main.md)); `0x31A1B8` a thread call on gp+0xDF4's object. |
| `0x31A3F8`, `0x31A590`, `0x31A5B8`, `0x31A5D8`, `0x31A5F8`, `0x31A688`, `0x31A690`, `0x31A728`, `0x31A7A0`, `0x31A7C8`, `0x31A7E0`, `0x31A7E8` | — | skim | The platform object's methods (above); `0x31A728` the loader thread. |
| `0x31AAD0` | — | skim | A shutdown path: a virtual call, CD, SIF and kernel calls. |
| `0x31AB50`, `0x31AB60`, `0x31AC40`, `0x31ADD8`, `0x31B190` | `mat4_inverse` (`0x31B190`) | skim | Determinants (2 × 2, 3 × 3, 4 × 4 cofactors) and the 4 × 4 inverse. |
| `0x31B210`, `0x31B270` | — | skim | A rotation matrix to a quaternion. |
| `0x31B478`, `0x31B5F8`, `0x31B778` | `quat_rotate_between` (`0x31B5F8`) | skim | Quaternion helpers: the rotation between two vectors (above; `0x31B478` a variant without callers); a weighted blend. |
| `0x31BA28`, `0x31BB08` | `math_sin`, `math_cos` | read | sin: x to within π/4 of n·π/2 (n = x·2/π ± 0.5 truncated), the odd polynomial on even n and the even one on odd n (constants gp−0x2EB0…gp−0x2E90), negated with n's bit 1 (ported `ssx3_hud::draw::game_sin`, the sine table's fill; `ssx3_rider::fpu::sin`); cos (2026-10-14): the same reduction (gp−0x2E8C…gp−0x2E6C, the same values), the even polynomial on even n, the odd on odd n, negated when n + 1 has bit 1 (`fpu::cos`). |
| `0x31BCF0` | `math_atan` | skim | atan (the input machine's op 20, 74 callers). |
| `0x31BE18` | `md5_transform` | skim | MD5's block transform, unrolled. |
| `0x31CE30`, `0x31CE70`, `0x31CF98` | `md5_init`, `md5_update`, `md5_final` | skim | MD5. |
| `0x31D0B0`, `0x31D0E0`, `0x31D128`, `0x31D258` | `spline_alloc` (`0x31D128`), `spline_free` (`0x31D258`) | read | The spline object: construct, delete, room for n points, free. |
| `0x31DBA8` | — | read | Evaluates a spline at 100 points, discarding them (no callers). |
| `0x31DCA0`–`0x31FB88` (28) | `dl_malloc` (`0x31E2E0`), `dl_free` (`0x31E828`), `dl_memalign` (`0x31ED90`) | skim | Doug Lea's malloc on the heap at `0x4FEC50`: malloc, free, memalign (and from the top, `0x31EFB0`), calloc (`0x31F320`), internal helpers (`0x31E1A0`, `0x31E9B0`, `0x31DCA0`, `0x31DD28`), statistics (`0x31F6E8`, probably `0x31F8F8`), creation (`0x31FA28`), the region's growth (`0x31FAA0`), the entry points `0x31FB20`, `0x31FB40`, `0x31FB88`. |
| `0x31FBB0`–`0x31FFF8` (25) | — | skim | The seven pools: build each free list, take a block (empty: the next size), give one back, count the free. |
| `0x320000`–`0x320010` (3) | — | skim | Pool counters (for `0x319F28`). |
| `0x3203E8`–`0x320610` (12) | — | skim | Inline methods emitted here: the platform base's destructor and stubs, the game manager's getters, forwarding to the platform's vtable, the platform's destructor; `0x3205F0`/`0x320610` call the static constructor. |
| `0x320630` | — | skim | The bit width of a count (debug code's only). |
| `0x3206B8`, `0x3206E0`, `0x320710`, `0x320738` | `input_value`, `input_value_args`, `input_test`, `input_test_args` | read | An input's action as a float or a test (above). |
| `0x320768`, `0x3207D0`, `0x320818`, `0x320878`, `0x3208E0`, `0x3209D8` | `inputmap_init`, `inputmap_delete`, —, `inputmap_parse`, `inputmap_compile_action`, `inputmap_finish` | read | Building a compiled map (above); `0x3207D0` its destructor; `0x320818` parses a file as it is, without the preprocessor (no callers seen). |
| `0x320A70`, `0x320AD8`, `0x320BD0`, `0x320C50` | `inputmap_value`, `inputmap_value_args`, `inputmap_test`, `inputmap_test_args` | read | Run an action's code in a fresh machine. |
| `0x320D60` | `inputpad_update` | read | A tick's sample into the button states: debounce, repeat (above). |
| `0x320EF0` | — | skim | The parser (0x109EC bytes): reads every statement (`0x322B60`). |
| `0x320FC8`, `0x321058`, `0x3210C0`, `0x321100` | — | skim | An error message ("%s(%d): "); skip to the next `;`; a tree node, freeing a tree. |
| `0x3211B0`, `0x321298`, `0x321348` | `inputparse_param_name` (`0x321348`) | read | `ButtonN`; the modifiers; `padtype`, `argN` (N < 8), `configN` (N < 23). |
| `0x321508`, `0x321598`, `0x3215A0` | — | read | Finds a defined name (no case); a parameter's and a button's operand. |
| `0x3215B8` | `inputlex_next` | read | The lexer: comments, line markers, operators, numbers (`f` allowed), names and the 14 keywords. |
| `0x322B60`, `0x322BA8` | `inputparse_statement` (`0x322BA8`) | read | Statements (above). |
| `0x322D30`, `0x322E80`, `0x323008`, `0x3231A0`, `0x3233C8`, `0x323530`, `0x3236A0`, `0x323C00`, `0x323E60` | `inputparse_ternary`, —, `inputparse_and`, —, —, —, `inputparse_primary`, `inputparse_func2`, — | read | The precedence levels, with constant folding (above). |
| `0x324070`, `0x324140` | `inputcode_compile_name`, `inputcode_gen` | read | A name's code and end (the −1 bug, above); the tree to instructions. |
| `0x324990`, `0x324BA0` | — | skim | Binary and unary instructions with temporary registers ("failed to allocate temporary register"). |
| `0x324D18`, `0x324D28`, `0x324DB0`, `0x324DC0`, `0x324EF8`, `0x324F18` | —, `inputvm_operand`, —, `inputvm_button`, —, `inputvm_run` | read | The machine (above): reset, operands, registers, buttons by modifier (table `0x48DC80`), parameters, the run. |
| `0x325A10`–`0x3264E8` (13) | `preproc_file` (`0x325A10`) | skim | The preprocessor ("PreProcBuf"): comments, `#include` ("%s%s"), `# line "file"` markers. |
| `0x326530` | — | skim | The pad cache's devices destroyed. |
| `0x3265A8` | `padcache_stop_motors` | read | Every device's motors to 0 (`pad_stop_motors`; from `gamemodule_tick` and `0x244A20`). |
| `0x326768`, `0x326790` | `padcache_count`, `padcache_values` | read | A device's count and values in the current sample. |
| `0x3267B8` | `pad_stop_motors` | read | Every motor to 0. |
| `0x326828`, `0x3268B8`, `0x326918` | `ps2pad_create_all`, `ps2pad_new` | read | Two `PS2Pad`s; one for a port and slot; its destructor. |
| `0x326978` | `ps2pad_read` | read | The libpad state machine and the 24 values (above). |
| `0x327200`, `0x327208`, `0x327298`, `0x3272C8`, `0x3272D0` | — | read | Two motors; set a motor (above); the base's destructor, motor count 0 and setter. |
| `0x3272D8`, `0x3272F0`, `0x327358` | — | skim | The patch grid cache ("AIFwdDiffCache", "AIFwdDiffHash"): clear, destroy, create. |
| `0x327588`, `0x3275F8`, `0x327678`, `0x3276C8`, `0x327730`, `0x327790`, `0x327870` | — | skim | Its hash lookup, insert and eviction; a grid from a Bézier patch by forward differences; a sphere-tree instance copied; a buffer copy. |
| `0x327AF8`, `0x327C38`, `0x327C98` | — | skim | A sphere tree against triangles; its debug drawing, recursive (the graphics manager's `+700`). |
| `0x327F80` | — | skim | The octree's removal ([world.md](world.md)). |
| `0x268030`–`0x269BC8` (74) | — | skim | Online play: `NetEvent` records and `cSetupMan_Update` lists (constructors, `StlBlock` growth, handlers taken by pointer), the unit's static constructor. |
| `0x269BE8`, `0x269C00` | — | read | The AI path's defaults (`+0x38` 46, `+0x3C` 1) and header items 100 and 101. |
| `0x269C40` | `path_place_point` | read | The reset point on a path (above). |
| `0x269D90`, `0x269D98`, `0x269DB8`, `0x269DE0` | — | read | The race piece's methods: clear and read its distance to the finish; its event query and junction check from the finish. |
| `0x269E60` | `path_start_event` | read | The first file-type-0 event's start, or −1. |
| `0x26A060` | — | read | Reads a step (direction, length). |
| `0x26A150` | `path_project` | read | The nearest point over all segments (above). |
| `0x26A360` | `path_project_cached` | read | The same from a cached segment (above). |
| `0x26A5E0` | `path_dir_at` | read | The segment's direction at a distance. |
| `0x26A6D8` | `path_box_distance` | read | Largest axis distance to the path's box. |
| `0x26A848` | `path_point_at` | read | The point at a distance; past the end, the end. |
| `0x26A970` | `path_length` | read | The sum of the steps' lengths. |
| `0x26AA98`, `0x26AAC8`, `0x26AAD0`, `0x26AB10` | — | read | Parse from data in memory; a stub; load a file then parse; whether loaded. |
| `0x26AB18` | `pathman_parse` | read | The block's tables (above). |
| `0x26AB98` | — | read | Reload the AI paths and race pieces from a file (no callers). |
| `0x26AC28` | `pathman_free` | read | Frees the paths, the pieces and the owned data. |
| `0x26AC98`, `0x26ACB0`, `0x26ACC0` | — | read | Race piece i; AI path i; `paths_near` for open paths. |
| `0x26ACE0` | `paths_near` | read | Paths near a point (above). |
| `0x26AEA0` | `track_paths_near` | read | The same over the race pieces (`0x1127F0`). |
| `0x26B038` | `track_paths_read` | read | The race pieces ("TrackPaths"). |
| `0x26B230`, `0x26B278`, `0x26B2C0` | — | read | A race piece's index, an AI path's (−1 if not found); whether a start record exists. |
| `0x26B308` | `pathman_find_start` | read | A start record by kind and id, else the first. |
| `0x26B3A8` | `pathman_nearest_open_start` | read | The nearest available kind-2 start's id. |
| `0x26B500` | `pathman_read_checkpoints` | read, ported | The timed checkpoints (seconds, distance) into the manager (`Course::checkpoint_times`). |
| `0x26B5A8` | `pathman_read_starts` | read | The start records, in place (above). |
| `0x26B770`, `0x26B790`, `0x26B7B0`, `0x26B7D0` | — | read | Copy 12, 4, 4 bytes unless the same address; an empty variadic stub (a removed debug print). |
| `0x26B810`, `0x26C138`, `0x26C140`, `0x26C160` | — | skim | The unit's static constructor (debug colours at `0x4D29C8` on); the third path class's empty methods (and getters for `+0x38`/`+0x3C`). |
| `0x26C180` | `playbackman_new` | read | The playback manager (above). |
| `0x26C2B0`–`0x26C820` (8) | — | skim | Its destructor, a recording's load from the big file ("PlaybackFile"), the frame buffers ("SaveFrameData", "CurrentFrame"), freeing, opening by mission, preparing. |
| `0x26C8D8`–`0x26CB20` (8) | `playback_start` (`0x26C970`) | read | Playback start and stop with their snapshots; `0x26C8D8` clears `+0x10` (from the scripts). |
| `0x26CB78` | `playback_input_tick` | read | Records or plays a tick's button values (above). |
| `0x26CD10`, `0x26CD48` | — | skim | A mission's slot; the playback's buffers. |
| `0x26CDC8`–`0x26D4F8` (17) | — | skim | Snapshot streams ("CmdFrame"): allocation, per-rider frames, copies through `0x2C82C8`, the snapshot's save wrapper. |
| `0x26D540` | `snapshot_save` | read | What a snapshot holds (above); its callees not followed. |
| `0x26D6B0`, `0x26D7B0`, `0x26D8B0`, `0x26D8F8` | — | skim | The world objects saved by group; the restore's wrappers. |
| `0x26DB80` | — | skim | A pass over the world objects after loading. |
| `0x26E068` | — | skim | A `DeadNode` world object ("Dead Object", `deadnode_new`). |
| `0x26E170`–`0x26E790` (25) | — | skim | Intrusive doubly linked lists (head, tail, count; nodes' `+0x14`/`+0x18`) and the replay's frame blocks ("Frame Block"). |
| `0x26E7E0`–`0x26EAB8` (7) | — | skim | Replay callbacks (dead nodes, objects), taken by pointer. |
| `0x26EAC0`–`0x26ECA8` (6) | — | skim | The replay's cameras: trigger modes and the camera object chosen (`cam_triggers_set_modes`, `cam_object_select`). |
| `0x26ECE0`–`0x26F578` (11) | — | skim | The replay's set-up, recording a frame (`0x26EF50`, 14 callers), its state (`0x26F1C8` sets it), loading ("simRequired field missing"). |
| `0x26F5C0` | — | skim | A replay getter. |
| `0x26F6A8`–`0x26FFA8` (11) | — | skim | The replay's end, its buttons (`input_test`, `input_value`) and tick, the camera's restore (`0x26FB78`), "ReplayCache", and `0x26FFA8` whether the replay's state (a table of 16) freezes the world. |
