# World scripts (Luno)

The mountain's live objects are run by scripts: EA's **Luno** virtual machine (`LunoVMRegister`, `LunoVMCallParam`, `cLunoTable`) executes bytecode stored in the world file, one block per location, and the scripts create the world objects ([world.md](world.md)) through 111 native commands. This is how the start gates open, the cable cars sway, textures scroll and much else moves.

## Where the scripts live

**ssb block kind 16** ("scripts", 49 blocks, one per location, resource id 0). The world keeps it as a location object (the block in place, offsets turned into pointers); the script manager (`[gp+0xD00]`, its `+0x28C` the world `[gp+0x16E0]`) reads it through the world's accessors (`0x3A66F8` … `0x3A6868`, by location; the location objects' own at `0x3AD7A0` … `0x3AD8C0`, each checking the location's state is 3, loaded). Fields (location 8's values):

| Offset | Content |
|---|---|
| `+0x00` | `0x1000`, `0x3800`, 0, the world's hash (`0x3F63F136`, the same in every world file) |
| `+0x10`, `+0x14` | the **startup scripts**: a count (5) and a list of script ids (u8 location, u24 index: 0, 1, 3, 20, 26), run when the scripts start (`0x309C40`) with register 0 the manager's context |
| `+0x18`, `+0x1C` | the **event records**: 231 records of six script ids (−1 for none), one per scripted object, by event 0–5 (`0x3ACC70`) |
| `+0x20`, `+0x24` | 10 records of 0x54 bytes, `+0x00` an id, `+0x4C` a script id (all run by `0x308AE0`) |
| `+0x28`, `+0x2C` | records of 0x40 bytes (none on location 8; `0x3091F0` each) |
| `+0x30`, `+0x34` | 29 entries at `0x1618` (not read) |
| `+0x38`, `+0x3C` | the **scripts**: 238 offsets, each to a Luno blob (by script index, `0x3AD7A0`) |
| `+0x40`, `+0x44` | the per-instance entries' data, and the location's instance count (3,052) |
| `+0x48` | a u16 per instance: its entry's index |
| `+0x4C`, `+0x50` | 1,027 entry offsets (variable-size entries, from `+0x40`) |
| `+0x54`, `+0x58` | 171 records (not read) |

**The instance link** (`0x3AC9B8`): at load each instance (the location's table `+0x1C`) gets `+0x88` = its entry, and its flags `+0x08` |= the entry's `+0x04` high half, that half shifted down, and 2. An entry: `+0x00` a count of extra 3-word items (the entry is 0x1C bytes plus 0xC each), `+0x04` flags, `+0x08` its event record (u8 location, u24 index; −1 for none), `+0x10` a hash (`0x7149F2CA` in most).

**A Luno blob**: the magic `LUN\0`, then `+0x04` T, the offset of its function table; `+0x10` the code, (T − 0x10) / 4 instruction words; at T 16-byte function records: `+0x04` the first instruction, `+0x08` the register count, `+0x0C` the call-argument slots. A script runs its function 0; `closure` makes references to the others.

## The virtual machine (`luno_run`, `0x222818`; `luno_call`, `0x222500`)

Values are 12 bytes: 8 of value and a u32 type: 0 nil, 1 integer, 2 float, 3 an integer kind (comparisons treat it unsigned), 4 a table (reference counted, `0x224DE8` new, `0x224E38` release), 5 a function (script, index). A call allocates its registers (the function's count, `0x4793C0`) and argument slots (`0x4793D0`, 16 bytes: a parameter tag, then a value); register 0 is the caller's argument, register 1 the result. Each instruction word is `op | A << 8 | B << 16 | C << 24`; the opcode < 0x2B (the jump table at `0x4793F0`):

| Op | | |
|---|---|---|
| 0x00 | `jmp` | pc = word >> 16 |
| 0x01, 0x02 | `jt`, `jf` | if R[A] is (not) truthy (nil false; numbers non-zero; tables and functions true), pc = word >> 16 |
| 0x03–0x08 | `eq`, `ne`, `ge`, `gt`, `le`, `lt` | R[A] = R[B] op R[C] as an integer 0/1; integer and float mixed compare as floats |
| 0x09, 0x0A | `or`, `and` | logical, nil counts as false (`or` with R[C] nil gives R[B] ≠ 0) |
| 0x0B, 0x13 | `mov` | R[A] = R[B] |
| 0x0C–0x0F | `add`, `sub`, `mul`, `div` | the result has R[B]'s type (integer or float); the integer divide traps on 0 |
| 0x10 | | R[A] = nil |
| 0x11 | `mod` | integers only, else nil |
| 0x12 | `settable` | R[A][R[B]] = R[C] (`0x225380`) |
| 0x14, 0x15, 0x16 | `loadk` | R[A] = the next word, typed 3, 1, 1 |
| 0x17 | `loadf` | R[A] = the next word as a float |
| 0x18 | `gettable` | R[A] = R[B][R[C]] (`0x225290`) |
| 0x19 | `newtable` | R[A] = a new table (32 slots) |
| 0x1A | | nothing |
| 0x1B | `call` | call the function R[B] with argument R[C], the result to R[A] (`0x222690`); nil: an error (`0x2224E8`) |
| 0x1C | `append` | R[A][R[B]] = R[C], then R[B] += 1 |
| 0x1D | `closure` | R[A] = function (this script, the next word) |
| 0x1E | `loadnil` | |
| 0x1F | `ret` | the result = R[A]; stop |
| 0x20 | `pushr` | push argument (tag A, R[B]) |
| 0x21 | `native` | call native B (the table at `0x441B38`) with the last C arguments, popping them; the result to R[A] |
| 0x22, 0x23 | `not`, `neg` | |
| 0x24 | `forloop` | while R[A] is within R[B] (R[A] ≤ R[B] for a step R[C] ≥ 0, R[B] ≤ R[A] for a negative one): R[A] += R[C] and jump to the next word; else go on past it |
| 0x25, 0x27 | `pushi` | push (tag A, the next word as an integer) |
| 0x26 | `pushf` | push (tag A, the next word as a float) |
| 0x28 | `pushb` | push (tag A, B as an integer) |
| 0x29 | `pushbf` | push (tag A, B as a float) |
| 0x2A | `retnil` | stop, the result nil |

**Natives take named parameters**: each argument's tag is the index of a parameter in the native's own block (a static default block, its types in a table: `0x445B48` for AnimObject, `0x445B90` Object, `0x445E38` UV scroll); an integer pushed to a float parameter is converted. Parameter 0 is the object id (u8 location, u24 instance id); left at its default (−1) it is the current instance (`manager+0x290`, set while an instance's event script runs).

## Events and activation

**Activation** (`world_activate`, `0x101B60`, each frame): a box of ±15,000 cm (`0x4A5BE0`) around each player is matched against the world's octrees (`0x144368`, cells widened by 0.2); at most every 20 ticks, unless someone has moved 2,000 cm since. Instances newly inside (flag `+0x08` bit 0x100) get **event 1** (`0x30A0C8`: with no world object yet and its location loaded, its event-1 script if it has one, `0x309F98`/`0x309FC0`; else the object's vtable `+0xAC`); those that left get `0x30A188`. Other events: 0, 3 and 4 come from the world-object base class's methods (`0x34F768`, `0x34F7A8`, `0x34F788`, each passing its instance, `+0x18`); 5 from an AnimObject's tick (`0x34E668` → `0x30A3B0`); 2 from `0x309D88`.

## The natives (`0x441B38`, 111)

Found by the class each allocates: 0 Object (`0x2FBDF8`: wraps an instance for scripting: id, a float, a flag), 1 Debounce, 3 AnimObject (`0x2FB9E0`), 4 AnimDelta, 5 AnimCombo, 6 AnimTeeter, 7 Boost, 8 Conveyor, 9 Counter, 11 FlexBridge, 12 Flag, 13 MeshAnim, 14 Floating, 16 MakeParticleData, 25 AddParticleData, 26 AddDynamicParticleData, 29 Hide, 49 FloatRail, 70 SpringRail, 71 DeadFade. 20 (`0x2FDFE8`) gives the instance's object a **UVScrollModifier** (`0x355658`): parameters 1 a material id, 3 the speed, 4 an angle, 11 a mode. The others are still to read; location 8's scripts use about 50 of them.

**Example: the cable cars** (location 8, instances 1592 and 2780: entries with event records 134 and 135). Event 1: AnimObject on itself with the defaults (looping its model's own animation), native 31 with 217, native 20 (material 1544, 90, ±35, mode 3); event 4: native 73 with 217. Nothing moves them along the cable: they hang and sway.

## Model object animation (AnimMats)

A model's object record (16 bytes, [world format](../formats/world.md)) has at `+0x08` the offset of an **animation track** (0: none); the model header's `+0x14` is the animation's length (the cable car: 2.6667 s). An AnimObject (`0x341568`, from parameters; base `0x34D478`) makes an animator per animated object (`0x34DF10`, 0xD0 bytes; `0x350E60` copies the track's header) and plays them: mode 1 loops (`0x341910`: the time += the rate, 1/60 a tick, wrapping between its start and end), 2 and others otherwise (`0x341988`, `0x341A00`).

**The track**: six floats, the translation and the rotation (x, y, z; degrees) when not animated; `+0x18` a mask of animated channels (bit k: channel k of tx, ty, tz, rx, ry, rz, …); `+0x20` a list of channel splines, one per set bit, each a count and a list of 24-byte segments (c3, c2, c1, c0, the start, the end): the value at time t is ((c3 t + c2) t + c1) t + c0 within the segment (`0x351000`, keeping each channel's last segment). The cable car's hanger: one channel, rx, four segments from +6.8° through −7.9° and back over 2.667 s.

**Its matrix** (`0x3512C8`): with (sx, cx), (sy, cy), (sz, cz) the sines and cosines of −rx, −ry, −rz in radians (degrees × 0.017453), rows (p' = p · M): (cy cz, −cy sz, sy), (sx sy cz + cx sz, cx cz − sx sy sz, −sx cy), (sx sz − cx sy cz, cx sy sz + sx cz, cx cy), then the translation.

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x222818` | `luno_run` | read | The VM. Above. |
| `0x222500` | `luno_call` | read | Registers, the argument, then `luno_run`. |
| `0x222690` | — | skim | A call from a script. |
| `0x309C40` | `scripts_start` | read | The startup scripts of every loaded location. |
| `0x3099B0` | `script_run_id` | read | Run a script by id. |
| `0x308AE0` | — | read | Run every location's 0x54-byte records' scripts. |
| `0x30A0C8` | `instance_activate` | read | Event 1. |
| `0x30A3B0` | — | read | Event 5 with the current instance set. |
| `0x3A66C8`, `0x3ACC70` | `instance_event_script` | read | An instance's script for an event. |
| `0x3AC9B8` | — | read | The instance links. |
| `0x101B60` | `world_activate` | read | Activation. |
| `0x144368` | — | read | Octree box query. |
| `0x2FBDF8`, `0x2FB9E0`, `0x2FDFE8` | natives 0, 3, 20 | read | Object, AnimObject, UV scroll. |
| `0x341568`, `0x34D478`, `0x34DF10` | AnimObject construction | read | |
| `0x341810`, `0x341910` | AnimObject tick, loop | read | |
| `0x351000`, `0x3512C8`, `0x31B918` | track sample, matrix, sincos | read | sincos gives (sin, cos). |
| `0x350FD0` | — | read | Where an animation starts: the first channel's first segment's start (the AnimObject's time and start; its end is the model header's `+0x14`). |
