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

**The instance link** (`scripts_block_link`, `0x3AC828`): at load each instance (the location's table `+0x1C`) gets `+0x88` = its entry, and its flags `+0x08` |= the entry's `+0x04` high half, that half shifted down, and 2; entries of collision kind 1 or 3 have `+0x0C` turned into a pointer to the collision block (the location's kind-12 table `+0x64`). An entry (several instances may share one; the cable cars' differ only in their event records): `+0x00` the **collision kind** (0 none, 1 a collision block of meshes, 2 the model's own meshes, 3 a SphereTree block; [Contact](#contact)), `+0x04` flags, `+0x08` its event record (u8 location, u24 index; −1 for none), `+0x0C` its collision block (u8 location, u24 id; −1 for none), then a 12-byte **part** per object of the instance's model: `+0x00` a float (1e30, `0x7149F2CA`, on most solid parts; 0 on the rest), `+0x04` 0, `+0x08` u16 flags (bit 0 solid, bit 1 touch), `+0x0A` a u16 tag (0xFFFF for none). The entry holds no count of its parts: the game takes the model's object count, and the entries lie back to back (the last ends at the `+0x48` table). On location 8: 1,136 instances collide with nothing, 1,497 with a block of meshes, 404 with their own meshes, 15 with a SphereTree.

**Instance flags** (`+0x08`): 0x20 and 0x40 let an instance collide (`instance_list_query`, `0x333F20`: 0x20 against the instance's bounds `+0x60`–`+0x74`, 0x40 against its object's, vtable `+0x164`/`+0x16C`, for objects that move). No entry gives 0x40: adding a modifier to an object (`object_add_modifier`, `0x354F78`) swaps the instance's 0x20 for 0x40, so an instance on a spline, scrolling, or pulled by a magnet collides where its object is; Object with its parameter 1 swaps back. On location 8 only the two cable cars are both moved and solid (the start gates' parts don't collide); 2 is set on every instance at load and cleared with 0x60 by Hide and DeadNode, so it is probably the drawing; 0x100 and 0x200 are activation's; 0x2000 keeps touches from firing (below). On location 8 the entries give 0x21 (1,704 instances), 0x01 (1,019), 0x20 (191), 0 (122) and 0x4021 (16).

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

## Named handlers

Scripts store functions in their location's table under a name's hash (`0x317340`: v = 16 v + c per byte, the top nibble folded back in with v ^= hi >> 23 ^ hi), and the game calls them by name (`0x309AF8` checks one is there, `0x309B78` calls it with the table as register 0): the race state fires **`StartlightBegin`** as the countdown begins (`0x2349A8`, outside mission modes 4–6; it also starts the countdown sound) and **`StartgateOpen`** at the go (`0x234B40`, when the countdown reaches 0); cue lists (`0x280610`, `0x2804D8`) fire others by hash. Location 8's script 3 defines `StartgateOpen` (AnimObject on the twelve start-gate parts, models 460 and 47) and a handler whose name isn't in the executable or the data (hash 171949283; it releases the same twelve with native 2, closing the gates).

## Events and activation

**Activation** (`world_activate`, `0x101B60`, each frame): a box of ±15,000 cm (`0x4A5BE0`) around each player is matched against the world's octrees (`0x144368`, cells widened by 0.2); at most every 20 ticks, unless someone has moved 2,000 cm since. Instances newly inside (flag `+0x08` bit 0x100) get **event 1** (`0x30A0C8`: with no world object yet and its location loaded, its event-1 script if it has one, `0x309F98`/`0x309FC0`; else the object's vtable `+0xAC`); those that left get `0x30A188`. Other events: 0, 3 and 4 come from the world-object base class's methods (`0x34F768`, `0x34F7A8`, `0x34F788`, each passing its instance, `+0x18`); 5 from an AnimObject's tick (`0x34E668` → `0x30A3B0`); 2 from `0x309D88`.

## Contact

**The query** (`instance_list_query`, `0x333F20`, over the instances near the rider, `Rider+0x860`): each instance whose flags and bounds pass is tested by `instance_query` (`0x334350`). An object on the instance may take the test over (vtable `+0x134`, then `+0x13C`). Otherwise, by the entry's collision kind, each model object k (with its matrix, the instance's scale `+0x84`) against: kind 1 the block's j-th mesh, j counting only the objects with geometry (a test of its box first, vtable `+0x4C`); kind 3 the SphereTree's; kind 2 the object's own mesh. A query in mode 1 (the rider's) skips parts with a tag, mode 2 takes only those. Each hit is a 0x80-byte record: `+0x00` the point, `+0x10` the normal, `+0x40` the distance, `+0x4C` the part's tag (else NaN), `+0x50` the instance, `+0x5C` the part (k).

**The rider's contact** (`rider_instance_contact`, `0x105398`, after each step, but not in state 9): the query, with up to 64 hits, from the rider's sphere tree (`Rider+0xAA0`), then `rider_instance_query` (`0x104E70`) picks one: a hit on a solid part with its float set wins over the others; among equals the one whose distance is nearest the query's own; ties go to the lower instance id (`+0x78`). With several hits, the normal becomes the average of the weighted solid ones. The instance ids hit are listed at `Rider+0x5B8` (−1 ended). Then, by the chosen part's flags:

- bit 1, with instance flag 0x2000 clear: the hit is kept for the next step: copied to `Rider+0x9E0` (so `+0xA30` is the instance), with `+0xA60` the point, `+0xA70` the rider's direction of travel, `+0xA80` the normal, `+0xA90` the speed into it (≥ 0);
- bit 0: the rider is pushed out (`0x1057B8`, `rider_hit_wall`, [crash.md](crash.md));
- with 0x2000 clear: `0x295DB0` (with the instance and part; by its manager `[gp+0x428]`, the sound natives', a sound).

Then the camera triggers ([camera.md](camera.md)).

**Event 2** (`rider_step_touch_and_tick`, `0x121818`, at the start of the next step, before the AI path and the tricks): with a kept hit, if its instance has an object, that object's touch handler (vtable `+0x144`; the base class's, `object_touch_default` `0x2D16E0`, does what follows; the wrappers', Object, AnimObject and the like on base `0x354D48`, are `0x355238`: if what they wrap says no (its `+0x4C` with the rider) nothing, else at most once per half second (`+0x20` set to 30 ticks, counted down by `wrapper_tick`) the base class's; the Debounce's is a stub, `jr ra`); else `script_event_touch` (`0x309D88`): the current instance is set; for a rider whose interface says so (`+0x44`, not read which), nothing more while `Rider+0x480` is set (outside game mode 4), else `0x309508` with the instance's id; then the instance's event-2 script runs with the environment (`0x3099B0` instead when the manager has none); last, if the instance now has an object, its vtable `+0x14C` with 0.5. Nothing debounces it: a rider inside a touch part fires event 2 every step, so the scripts make an object (DeadNode, MeshAnim), after which the object's handler takes the touches.

**What touches do on location 8**: 948 parts are touch only (the trees' foliage: kind 1, part 1 of the redwoods), 404 instances collide with their own meshes, all touch only but three (signs, neon tubes, shrubs, collectables); 50 of them break (event 2: native 2, a DeadNode, then native 13, MeshAnim). The trigger volumes are touch only too (the backcountry volumes, 26 parts, and the reset planes, 12), while `startmode_collide` is solid (the barrier at the start).

## The natives (`0x441B38`, 111)

By the class each allocates or the modifier it adds to the instance's object: 0 Object (`0x2FBDF8`: wraps an instance for scripting: id, a float, a flag), 1 Debounce, 2 DeadNode/RestoreNode, 3 AnimObject (`0x2FB9E0`), 4 AnimDelta, 5 AnimCombo, 6 AnimTeeter, 7 Boost, 8 Conveyor, 9 Counter, 11 FlexBridge, 12 Flag, 13 MeshAnim, 14 Floating, 15 RollerModifier, 16 MakeParticleData, 17 and 18 ParentModifier, 19 SplineModifier (`0x358F28`: one instance along a spline, a random start offset), **20 MultiSplineModifier** (below), 21 UVScrollModifier (`0x2FDFE8` → `0x355658`, `0x35F1B0`, ticked by `0x35F298`; defaults `0x4FB1E0`: 1 the mode (5), 2 and 3 the offset to start at, 4 and 5 the speed a tick (1/60), 6 and 7 the run and the rest (s; 1, 0), 8 a turn rate; the offset moves by the speed each tick while running and wraps within ±1; at the end of each run the timer restarts, resting if the rest is set, and modes 2 and 6 reverse the speed, 6 scaling each step by min(t, run − t) / run), 22 TexFlipModifier, 23 PositionModifier, 24 BoostModifier, 25 ParticleModifier, 26 DynamicParticleModifier, 29 Hide (`0x2FF878`: replaces the instance's object with a Hide object, type 0x10, clearing instance flags 0x60 and 2 for 4; 2 with parameter 1 = 0 makes a DeadNode (type 6, `0x3501A0`), = 3 a RestoreNode (0x13, `0x350A28`), both clearing the same flags, and = 1 releases the object and restores the entry's flags (`0x2FBFE8`)), 48 RailModifier, 49 FloatRail, 70 SpringRail, 71 DeadFade, 90 MagnetModifier, 95 AvaSplineModifier, 97 HaloModifier, 105 MultiParticle. 40 (`0x30A590`) queries mission state (false outside mission mode, 4, except kinds 0xF and 0x13, the statistics' unlocks); 43, 42 and 108 test the game mode (`0x303B20`, `0x303AB8`, `0x303B88`): parameter 0 indexes a table (`0x4461F8` (0–6, 0), `0x4461E8` (0, 1, 2, 0), `0x446218` (0–13, 1)) and the result is whether the entry equals the mode byte `0x535610`, `0x535611` or `0x535612` (0, 1 and 0 in the race snapshots); 88 keeps a list of up to 64 instances (`[gp−0x6F0]`; 2 adds, 3 removes) and can give an instance's mesh group the material at `0x536090`; 84 sets the object's `+0x24`, 87 calls its vtable `+0x14C` with parameter 1. The sound natives: 30, 31, 73, 107 (`[gp+0x428]`). The rest are still to read.

**MeshAnim** (`native_meshanim`, `0x2FCD18`; defaults `0x4FAFE8`, types `0x445C60`; built by `meshanim_new` `0x351608` and `meshanim_scatter` `0x351CF8`, ticked by `meshanim_tick` `0x351FC8`; type 0xB): breaks an instance into its objects. Parameters: 0 the instance, 1 (0; kept at `+0x6B0`, not read), 2 the gravity (0.1, `gp−0x3394`), 3 the wind's share (1: the manager's wind `+0x294`, its `+0x10` × |`+0x30`|, joins the added velocity), 4 the time (2 s), 5–7 the velocity's spread (600, 300, 600 cm/s), 8–10 a velocity added (0), 11 the spin (360°/s), 12 (−1, kept at `+0x24`), 13 and 14 another instance and object index whose matrices the pieces start from. Made only on an instance without an object or one `object_make_check` (`0x2FAB60`) allows (not over a Fence, DeadNode or DeadFade); the old object is told to go (vtable `+0xC` with 3). Each object k becomes a piece at its world matrix (the instance's, with the scale `+0x84` on the object's offset) as a position and a quaternion; it gets a random axis (a random vector in the unit cube, normalised), a turn rate of the spin (in radians a tick) × (0.5 + 0.5u), and a velocity in cm per tick: the added velocity × the tick, plus (±vx u, ±vy u, vz u) / 60 with u fresh random numbers in 0–1 and random signs for x and y only (up is always up). The instance's flags lose 2 and gain 4 (its pieces are drawn instead) and lose 0x60 (no collision). Each tick, while the time lasts: every piece turns, q ← q ⊗ (axis sin(r/2), cos(r/2)), normalised; then moves by its velocity, whose z then drops by gravity × 980 × the tick (cm/s taken from cm per tick: with 0.1, about 6 g). When the time runs out, vtable `+0x114` with 1 (`0x3521D0`): the instance's event 4 if it has a script for it (`0x2D1710`: `0x30A2C0` asks, `0x30A2E8` runs it); else by parameter 1: 0 the object goes and a DeadNode takes its place (`0x34F8F0`), 2 the object goes (the base destructor `0x34F6B8` puts the instance's flags back to its entry's and sets 2: the instance whole again), 1 it stays (its pieces far below by then). The vtable (`0x48F048`): `+0x14` the tick, `+0x0C` the destructor `0x351CD0`. 593 calls, all in events other than activation; on location 8 the 50 breakables (signs, collectables, tree tops) use it from their event 2: e.g. the hub's info sign (instance 22) makes itself a RestoreNode (gone) and a MeshAnim of its broken copy, instance 1175 (five objects at the same place, hidden till then), up 700 cm/s more; a tree top's copy falls at gravity 0.1 with the default spread.

**Debounce** (native 1, `0x2FC4F8`; defaults `0x4FAF28`: 1 the time (1 s), 2 what follows (1), 3 the drawing (−1); `0x3426D0`, type 0, vtable `0x490060`): wraps the instance's object (`0x3559D8`), its tick count the time × 60. Parameter 3 = 0 clears the instance's flags 1–8; 1 sets 1 and moves the drawing to the object (2 off, 4 on), as −1 does for an instance with 1 and 2. Its touch handler (`+0x144`, `0x360FC0`) is a stub, so the instance's event 2 is off while it lasts. Each tick (`0x355C60`, the wrapper's: it ticks the modifiers, then `+0x7C`, `0x342850`) the count drops; at 0, `+0x114` (`0x342960`): event 4 if the instance has a script for it (the Debounce stays, its count spent), else by parameter 2: 0 a DeadNode, 3 a RestoreNode, else the object goes (the instance back as its entry has it). When what it wraps ends first, `+0x11C` (`0x3428A0`): 0 a DeadNode, else it goes. On location 8 the start's fire trigger debounces itself for a second, then names another instance (native 44) to animate.

**AnimTeeter** (native 6, `0x2FB1C0`; defaults `0x4FAE00`; `0x341C68`, type 4, vtable `0x490268`, a wrapper): the instance's animation time as a damped spring. Parameters: 1 the gain (0.6, × 1e−6), 2 the bounce at the ends (0), 3 the most it moves (60, × 1/30 / 60 s a tick), 4 the spring (0.02), 5 its rest (frame −10, × 1/30), 6 the damping (0.6), 7 a bit per object whose push is turned round, 8 and 9 its range in frames (−1: 0 and the animation's length). Each tick (`+0x7C`, `0x341E20`): the time moves by speed × tick (capped); the speed gains (−spring (time − rest) + |gain| × force − damping × speed) × tick; at an end the time stops there, the speed × the bounce if over 0.1, else 0; the force is cleared; then its animation part (`0x34E668`). **The force** comes from the riders: each tick on a rail, `rail_step` calls the rail's object's `+0x154` (`0x34E160`: the rail point's velocity from the object's motion, linear and angular, added to the hit, so the rider rides along) and `+0x15C` with (0, 0, −980); an AnimTeeter's (`0x342000`) takes the rail's object k (the hit's `+0x5C`, the RailModifier's parameter 2), and if it animates and the force is over 100, r = the point − the object's place (turned round for a negative gain and for the objects in parameter 7), and adds (the object's y axis) · (r × force). (The constant vector `0x4FEB50` is (0, 1, 0), set with its neighbours at start-up by `0x320018`: `0x4FEB30` (0, 0, 0, 1), `0x4FEB40` x, `0x4FEB60` z.)

**Boost** (native 7, `0x2FBBF0`; defaults `0x4FAEC8`; `0x340E50`, type 8, vtable `0x490E50`, on the object base): 1 the mode (0), 2 a time (1 s, × 60 ticks), 3 a factor (`+0x34`), 4 a speed (km/h, × 27.78), 5–7 a direction (none: the rider's own way; none in mode 2: the instance's −y). Each tick (`0x341098`) it runs over the riders (`0x2D1818` the count, `0x2D1830` each one's interface) and, for each touching its instance (the rider's `+0x1C`: the instances its last query hit, `Rider+0x5B8`), `+0x17C` (`0x3412E0`): with the direction d and the rider's velocity v, short = speed − v·d; mode 2 adds d × speed × factor × tick to v while v·d ≥ 0, the others d × short × factor × tick while short > 0; a negative factor instead `+0x184` (`0x341238`), v × (factor + 1) × tick. Mode 0 always pushes; mode 1 pushes from the start and ends (`+0x114`) once its time is out and no rider is in it; mode 2 waits out its time first (and skips riders whose interface `+0x4C` says so). All 26 calls make one-way volumes (`onewayvolume`, mode 2 at 100 km/h, factor 0.9, along the instance's y) in the areas between the courses (locations 2–20); not ported.

**MagnetModifier** (native 90, `0x3051A0` → `0x3554C0`, `0x356DA8`; defaults `0x4FB758`: 1 a reach, 400, kept at `+0x40` and not read; 2 a speed, 30 km/h × 27.78): on the collectables (on location 8, 30 at activation). The wrapper's touch handler asks the object's modifiers first (`+0x4C`, `magnet_touch` `0x357128`): with no rider, a rider whose interface's `+0x44` says so (as for event 2: taken to be a person's) becomes its rider and the touch is dropped; after that only that rider's touches pass, and only once the magnet is done (`+0x54`). Each tick (`magnet_tick`, `0x356EC0`) the time `+0x4C` grows by the tick and the instance (the modifier's position `+0x10`) moves toward its rider (`0x2D1880`) by d × (speed / |d|) × time, the whole way once within 50 cm or past it (done). So a collectable flies to the player who touches it, faster and faster, and the next touch collects it (its event 2: on location 8 a MeshAnim of its copy, then a Debounce).

**Flags** (native 12, `0x2FC6F0` → `0x34A8A0`, type 10; defaults `0x4FAF40`, taken in by `0x34A750`): the instance's own drawing goes to the flag (flag 2 off, 4 on) and it joins the flag manager's (`0x2D19D8`) group with the same parameters (`0x34C010`: 15 slots of 0x188 bytes, compared by `0x34AAB0`), or starts one (`0x34AB00`), whose grid of 8 columns by 2 rows (5 if a wave across is over 0.01 cm) is made from that first flag's quad (`0x34ACF0`: the renderer's four corners, UVs and colours, `+0x30C`, bilinear: (q0 (1 − u) + q1 u)(1 − v) + (q2 (1 − u) + q3 u) v) with its four phases random. Parameters: 1 held at the first column (on), 2 at the last, 3 the first row held; per wave a phase speed (a turn a second), an amplitude (cm) and a frequency along the flag (4–6, 7–9, 10–12, 13–15; defaults 1, 25, 1 then 1, 0, 1); 16–18 the droop without wind, 19–21 in it; 22 the share of wind it always feels; 23 and 24 a texture scroll. Each tick (`0x34B2E0`) every phase moves by its speed × k, k = share + wind × (1 − share), the wind being the manager's `+0x10` (its tick, `0x34C130`: a random walk in 0–1, a step a second drawn in ±0.15, 0.3 or 0.45 by the peak, `0x2D18C8`, kept within 0–1 and run in linearly over the second), and the scroll by its speed; every other frame (a parity it keeps) the grid is made (`0x34B768`, the sine table `0x5049B8`, 512 entries, filled at start-up): each column, at x = i / 7 and "free" = x (1 − x past half when held at both ends, the last column first when held at the last), moves by waves 0 and 1, out of the flag by amp k free sin 2π(x f − phase) and along it by the running sum of amp k free cos (unless held at both ends), and by the droops (in wind × k + calm × (1 − k)) × free; then each point at row v = j / (rows − 1) by waves 2 and 3, out by amp k free sin 2π((x + v) f / 2 − phase), along by amp k (free + v) / 2 cos, and up by amp k v sin (wave 3: (1 − v)). With parameter 3 the first row stays and the writing doesn't move on (the rows below land a row up; none of location 8's flags uses it). On location 8 the banners (`flg_…_flaga/b`, 33) hang from their tops and wave (amplitudes 70, 0, 30, 30; in wind they droop 210 cm out of their plane; share 0.6), and the streamers (`…streamer…`, 8) are held at their last column and hang 800 cm down without wind.

**Particles** (not ported): native 16 (`0x2FD148`, 725 calls, MakeParticleData) fills a 0xE0-byte record of 56 parameters (defaults `0x4FB040`, types `0x445CB0`; parameter 54, `+0xD8`, the instance) and, unless the instance's object refuses (`object_make_check` with 0xD), makes a Particle object (`0x357370`: a wrapper, type 0xD, vtable `0x48E7D0`) that wraps the object there and carries a ParticleModifier (`0x355778` → `0x345388`, 0x1F0 bytes, added by `0x355120`) built from the record: the emitter lives in the modifier. Natives 25 (ParticleModifier), 26 (DynamicParticleModifier) and 105 (MultiParticle) are the others; the world's particle blocks (kinds 4 and 5) aren't parsed.

**Small natives**: 44 (`0x302690`) makes the instance parameter 0 names the manager's current one (`+0x290`), the target of the natives after it that leave parameter 0 out (the touch triggers name what they set going this way); 52 (`0x302E58`) returns 1 if the instance (parameter 0, else the current one) has an object, else 0; 58 (`0x2FFA80`, 1,063 calls) unhides: an object that is or wraps a Hide (vtable `+0x54` with 0x10) is destroyed, the instance back as its entry has it; 61 (`0x303158`) returns the current instance's id (`+0x78`) or −1; 54 (`0x3013A8`) returns the object's vtable `+0xF4` as a float, −1 without one (an AnimObject's: its time × 30, frames); 55 (`0x3016F0`) returns its `+0x104` with parameter 1 / 30 (an AnimObject's compares that with its time; not decoded); 87 (`0x304B60` → `0x355350`, 624 calls; parameter 1, 1 s) calls the object's `+0x14C` if it takes modifiers: the wrappers' (`0x355320`, a stub Ghidra has no function for) sets the touch cooldown `+0x20` to that many seconds × the ticks per second (and `script_event_touch` sets it to half a second after each event 2, overriding a delay set inside it); 47 (`0x302B18`) passes an id to the manager's goal lists (`0x30A450` mode 2, `+0x2B8`: the challenges' bookkeeping). Object (native 0) is built by `0x356878` on the wrapper base (`0x354D48`, vtable `0x4907F0`): parameter 1 set clears the instance's 0x40 and sets 0x20, parameter 2 (or flags 1 and 2 both set) moves the drawing to the object. AnimObject's vtable is `0x490480` (its `+0x14` the wrapper tick). Many vtable slots at `0x36xxxx` are short this-adjusting stubs Ghidra hasn't made functions of.

**An instance's object** (`instance+0x0C`, one at most): making one (`0x2FAB60`) leaves an instance holding a Fence (9), DeadNode (6) or DeadFade (0x16) alone; one of the wanted type restarts (vtable `+0x12C`); MeshAnim, Debounce, Particle and DeadFade wrap the one there; any other is destroyed with its modifiers and replaced. Modifiers attach only to an object whose vtable `+0x84` says yes (`0x360898`: Object, type 0x11, and AnimObject, type 1; Hide, DeadNode and RestoreNode say no, `0x3603E0`).

**The SplineModifier** (native 19, `0x2FDBF8`; defaults `0x4FB178`, types `0x445DD8`; `0x358F28`, ticked by `0x359160`, placed by `0x3592F8`): 1 the spline, 2 the end mode (1), 3 the facing (3), 4 the speed (km/h, 20), 5 a turn (degrees), 6 a position to start at, 7 a random spread added to it (`0x317558`), 8 moving (1), 9 an acceleration (m/s², × 100) and 10 for how long (s). Each tick it accelerates while its time lasts, then moves; past an end it stops and turns its speed round (end modes 0 and 4, backed off 0.1 cm), bounces (2) or wraps. Faced and turned as below.

**The MultiSplineModifier** (native 20, `0x2FDDE8`; defaults `0x4FB1A8`, types `0x445E08`; built by `0x359A50`): parameter 1 a spline (u8 location, u24 id; required), 2 the facing (3), 3 the speed in km/h (20; × 27.778 to cm/s), 4 a turn (degrees), 5 a position to start at (cm), 6–9 a vector (1, 0, 0, 0), 10 a flag (1), 11 the number of copies (2). The position starts at 0, or the spline's length for a negative speed; each tick (`0x35A028`) it moves by the speed × the tick and wraps round the length. The instance and its copies (`0x35A0C0` makes them) sit at the position + k × length / count (`0x35A6E8`): sampled by distance (`0x344D10`, `0x344B10`: the world spline's segments each have a cubic from distance to their parameter, `+0x50`, and their start distance, `+0x84`), facing the tangent T: yaw −atan2(Ty, Tx) for facings 2 and 3, pitch atan2(Tz, √(Tx² + Ty²)) for 1 and 3 (the matrix rows (cp cy, −cp sy, sp), (sy, cy, 0), (−sp cy, sp sy, cp)), the turn applied first about the model's Z, at the point.

**Example: the cable cars** (location 8, instances 1592 and 2780: entries with event records 134 and 135). Event 1: AnimObject on itself with the defaults (looping its model's own sway), native 31 with 217 (a sound), native 20 on spline 6 (a 316 m line under the cable) at 35 km/h (−35 for the other), turned 90°, three copies; event 4: native 73 with 217. So six cars run the line, three each way, 105 m apart, each swaying.

## Model object animation (AnimMats)

A model's object record (16 bytes, [world format](../formats/world.md)) has at `+0x08` the offset of an **animation track** (0: none); the model header's `+0x14` is the animation's length (the cable car: 2.6667 s). An AnimObject (`0x341568`, from parameters; base `0x34D478`) makes an animator per animated object (`0x34DF10`, 0xD0 bytes; `0x350E60` copies the track's header) and plays them: mode 1 loops (`0x341910`: the time += the rate, 1/60 a tick, wrapping between its start and end), 2 and others otherwise (`0x341988`, `0x341A00`).

**The track**: six floats, the translation and the rotation (x, y, z; degrees) when not animated; `+0x18` a mask of animated channels (bit k: channel k of tx, ty, tz, rx, ry, rz, …); `+0x20` a list of channel splines, one per set bit, each a count and a list of 24-byte segments (c3, c2, c1, c0, the start, the end): the value at time t is ((c3 t + c2) t + c1) t + c0 within the segment (`0x351000`, keeping each channel's last segment). The cable car's hanger: one channel, rx, four segments from +6.8° through −7.9° and back over 2.667 s.

**Its matrix** (`0x3512C8`): with (sx, cx), (sy, cy), (sz, cz) the sines and cosines of −rx, −ry, −rz in radians (degrees × 0.017453), rows (p' = p · M): (cy cz, −cy sz, sy), (sx sy cz + cx sz, cx cz − sx sy sz, −sx cy), (sx sz − cx sy cz, cx sy sz + sx cz, cx cy), then the translation.

## The port

`ssx3_formats::world::script` parses the blocks, `model::Track` the object tracks and `spline::Spline::at_distance` samples by distance. `ssx3_script::vm` is the VM; `ssx3_script::world::Runtime` runs a location: the startup scripts, activation (a box of ±150 m around the player tested against the instances' bounds, where the game tests octree cells), each instance's event-1 script once, and the natives so far: Object, AnimObject, Hide, native 2, the SplineModifier, the MultiSplineModifier, the UV scroll, the mode tests (with the race's mode bytes) and mission state, keeping each instance's object as the game does (the sounds do nothing); it counts calls to the rest. `Runtime::fire` calls a named handler; the race fires `StartlightBegin` and `StartgateOpen`. The game crate spawns animated models as a tree of object entities, poses them by their tracks, moves instances on their splines and draws the copies in their model's rest pose (whether the game animates the copies isn't read).

Contact: `ssx3_ride::collide::from_world` places each instance's collision by its entry (kind 1 the block's meshes, kind 2 the model's own; SphereTrees aren't decoded), a part without bit 0 passed through and one with bit 1 marked as a touch; parts with a tag are left out. `CollisionWorld::touched` picks the hit as the rider's contact does (a solid part first, then the deepest, where the game compares distances), and the race reports it (`RaceEvents::touches`); `Runtime::touch` runs event 2, unless the instance holds an object other than Object or AnimObject (whose touches come at most every half second) or a Debounce. `ssx3_ride::scripted::Scripts` keeps the runtimes in step with the collision: instances holding a Hide, DeadNode or RestoreNode are switched off (`CollisionWorld::set_off`), and the game crate stops drawing them. Moved instances collide where they are: `Runtime::poses` gives an animated or spline-borne instance's objects in the world (its spline's matrix or first copy's in place of its own, its objects by their tracks down the parent chain), and `CollisionWorld::set_pose` takes that instance's triangles out of the grid and tests them by moving the query back to where they were built. On location 8 that is the cable cars and the falling billboard (an AnimObject from the backcountry volume beside it), whose standing hull no longer stays behind once it falls. The RailModifier (native 48: `0x2FEEF0` → `0x355900`, which skips a spline the object already has, `0x352EE0`, and builds `0x35B1D0`: the spline's segments put into the rail grid, `0x327F80`, against the object's bounds) is ported as `Runtime::rail_mods`; `ssx3_ride::scripted` makes each such spline a rail (`Rails::attach`, taking over the rail of that spline if the names already made one) that moves with its instance's root object (`Rails::move_rail`). On location 8 the backcountry volume beside the falling billboard attaches its top edge and a rail beside it, which come down with it; the log teeters attach theirs to their AnimTeeters' object 1. The flags are ported (`ssx3_script::flag`, the wind `Runtime::wind`, Peak 1's unless set; the grid every frame; the game crate draws each group's grid as one mesh its instances share, in place of their quads); the magnet is ported (`ssx3_script::world::Magnet`; `Runtime::touch_by` takes the rider and whether a person drives it, `Runtime::riders` their places; the game crate counts the autopilot as the player); the AnimTeeter is ported (`ssx3_script::world::Teeter`; the riders' weight through `Scripts::rail_weights`; not its animation part's event 5); a moving rail carries the rider (`Rails::velocity`, its last tick's move, in place of `0x34E160`'s from the object's motion: the grind takes the velocity relative to it and adds it back, as `rail_step` does with `Rider+0x3D0`). Not ported: `0x309508`, the contact sound (`0x295DB0`), the copies' collision, and AnimObjects' bounds (the game tests a 0x20 instance's static box before its posed objects). The MeshAnim is ported (`ssx3_script::world::MeshAnim`; not from another instance's matrices, no wind; its end by event 4 or parameter 1), the Debounce (not what it wraps ending first, its restart, nor parameter 3 = 1's drawing) and natives 44, 52, 58, 61 and 87, and the game crate places each mesh of a static instance by its object's piece while it runs, then leaves the instance hidden. With every instance of a model now colliding (on location 8, 1,512 hulls where the names gave 285), the AI riders on course 8 meet objects the game's paths may avoid (a challenge gate's post at 1,177 m holds some for seconds).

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
| `0x3AC828` | `scripts_block_link` | read | The block's offsets to pointers; the instance links. |
| `0x333F20` | `instance_list_query` | read | A query against the instances near a rider (flags 0x20, 0x40, bounds). |
| `0x334350` | `instance_query` | read | One instance, part by part, by its entry's collision kind. |
| `0x104E70` | `rider_instance_query` | read | Picks the rider's hit among the query's. |
| `0x105398` | `rider_instance_contact` | read | After each step: the hit kept for event 2, the push-out, the sound. |
| `0x121818` | `rider_step_touch_and_tick` | read | Event 2 (or the object's handler) for a kept hit, then the step's ticks. |
| `0x309D88` | `script_event_touch` | read | Event 2: the instance's script. |
| `0x2D16E0` | `object_touch_default` | read | An object's touch handler (vtable `+0x144`): event 2. |
| `0x2FCD18` | `native_meshanim` | read | Native 13: a MeshAnim on an instance. |
| `0x2FAB60` | `object_make_check` | read | Whether a new object may replace an instance's (Fence, DeadNode, DeadFade stay; MeshAnim and others wrap). |
| `0x351608` | `meshanim_new` | read | The pieces at their objects' matrices; the instance's flags. |
| `0x351CF8` | `meshanim_scatter` | read | Each piece's axis, turn rate and velocity. |
| `0x351FC8` | `meshanim_tick` | read | Turn, move, fall; the end. |
| `0x3521D0` | `meshanim_end` | read | MeshAnim's end (vtable `+0x114`): event 4, else by its parameter 1. |
| `0x34F8F0` | `object_die` | read | An object's death: destroyed, a DeadNode in its place. |
| `0x34F6B8` | `object_base_destroy` | read | The object base destructor: the instance's flags back to its entry's, drawn. |
| `0x2D1710` | `script_event4` | read | Event 4 for an instance, if it has a script for it (true if so). |
| `0x2FC4F8` | `native_debounce` | read | Native 1: a Debounce. |
| `0x3426D0` | `debounce_new` | read | The Debounce: its count, its end mode, the instance's drawing flags. |
| `0x342850` | `debounce_count` | read | The Debounce's count down (vtable `+0x7C`); at 0 its end. |
| `0x342960` | `debounce_end` | read | The Debounce's end (`+0x114`): event 4, else DeadNode, RestoreNode or gone. |
| `0x3428A0` | `debounce_wrapped_end` | read | The Debounce's end when what it wraps ends (`+0x11C`). |
| `0x355C60` | `wrapper_tick` | read | The wrapper objects' tick (vtable `+0x14`). |
| `0x302690` | `native_set_current` | read | Native 44: the current instance. |
| `0x302E58` | `native_has_object` | read | Native 52: whether an instance has an object. |
| `0x2FFA80` | `native_unhide` | read | Native 58: a Hide destroyed. |
| `0x304B60` | `native_touch_delay` | read | Native 87: the object's `+0x14C` (`0x355350`) with parameter 1. |
| `0x303158` | `native_current_id` | read | Native 61: the current instance's id. |
| `0x3013A8` | `native_object_frame` | read | Native 54: the object's `+0xF4` (an AnimObject's frame). |
| `0x3016F0` | `native_object_at` | read | Native 55: the object's `+0x104` with parameter 1 / 30. |
| `0x302B18` | `native_goal` | read | Native 47: an id to the goal lists (`0x30A450`). |
| `0x355238` | `wrapper_touch` | read | The wrappers' touch handler: what they wrap, a half-second cooldown, event 2. |
| `0x34F8C8` | — | read | A thunk to `object_touch_default`. |
| `0x2FBDF8` | — | read | Native 0: an Object. |
| `0x356878` | `object_new` | read | The Object: its collision and drawing flags. |
| `0x354D48` | `wrapper_new` | read | The wrapper objects' base. |
| `0x354F78` | `object_add_modifier` | read | A modifier on an object; the instance's 0x20 becomes 0x40. |
| `0x2FD148` | `native_particle` | read | Native 16: the particle record; a Particle object. |
| `0x357370` | `particle_new` | read | The Particle: a wrapper with a ParticleModifier (`0x355778` → `0x345388`). |
| `0x2FC6F0` | `native_flag` | read | Native 12: a Flag. |
| `0x34A8A0` | `flag_new` | read | The Flag object: its instance's drawing, the manager. |
| `0x34A750` | `flag_params` | read | The parameters into the flag record. |
| `0x34C010` | `flags_add` | read | A flag into the group with its parameters, or a new one (15 at most). |
| `0x34AB00` | `flag_group_add` | read | Its first flag sets up the group. |
| `0x34ACF0` | `flag_group_new` | read | The grid from the first flag's quad; random phases. |
| `0x34B2E0` | `flag_tick` | read | The phases, the scroll, the grid every other frame. |
| `0x34B768` | `flag_grid` | read | The waves on the grid. |
| `0x34C130` | `flags_tick` | read | The wind's random walk; each group's tick. |
| `0x2D18C8` | — | read | The peak (1–3) of where the player is. |
| `0x3038C8` | `native_crowd` | read | Native 88: mode 0 gives an instance's mesh (object, mesh) the material at `0x536090` (`0x229810`; on location 8 the 2D crowds' meshes), 2 adds it to a 64-slot list (`0x229778`; the camera flashes), 3 takes it out (`0x2297C8`). |
| `0x2FBBF0` | `native_boost` | read | Native 7: a Boost. |
| `0x340E50` | `boost_new` | read | The Boost: mode, time, direction, speed. |
| `0x341098` | `boost_tick` | read | Pushes the riders touching it; its end. |
| `0x3412E0` | `boost_push` | read | Toward the speed along the direction (`+0x17C`). |
| `0x341238` | `boost_scale` | read | The rider's velocity × (factor + 1) × tick (`+0x184`). |
| `0x2FB1C0` | `native_teeter` | read | Native 6: an AnimTeeter. |
| `0x341C68` | `teeter_new` | read | The AnimTeeter's parameters. |
| `0x341E20` | `teeter_tick` | read | The spring on the animation time (vtable `+0x7C`). |
| `0x342000` | `teeter_push` | read | A rider's weight on a rail of it: torque about its object's y (`+0x15C`). |
| `0x34E160` | `anim_rail_motion` | read | A rail point's velocity from its object's motion, added to the hit (`+0x154`). |
| `0x320018` | — | read | Start-up constants, among them the unit vectors at `0x4FEB30`–`0x4FEB60`. |
| `0x2FEEF0` | `native_rail` | read | Native 48: a RailModifier on an object that takes modifiers. |
| `0x355900` | — | read | The RailModifier unless the object has one for that spline (`0x352EE0`). |
| `0x35B1D0` | `railmod_new` | read | The spline's segments into the rail grid (`0x327F80`), with the object's bounds. |
| `0x3021B8` | `native_modifiers` | read | Native 69: each modifier's `+0x1C` (a reset: the magnet back to its start) for parameter 1 = 0, or a step (`+0x14`, those done destroyed) for 1. |
| `0x34F5C8` | `object_base_new` | read | The object base: its instance, vtable `0x4915F0`; an inactive instance is told (`0x2D1918`). |
| `0x3051A0` | `native_magnet` | read | Native 90: a MagnetModifier (`0x3554C0` → `0x356DA8`; 1 a reach, 400; 2 a speed, 30 km/h). |
| `0x356EC0` | `magnet_tick` | read | The magnet's tick: toward its rider (`+0x44`), its speed × the time so far each tick, done within 50 cm. |
| `0x357128` | `magnet_touch` | read | A rider's touch (`+0x4C`, from `wrapper_touch`): the first player becomes its rider (no event); then only that rider's touches count, once it has arrived. |
| `0x101B60` | `world_activate` | read | Activation. |
| `0x309AF8`, `0x309B78`, `0x317340` | named handlers | read | Has one, call one; the string hash. |
| `0x2349A8`, `0x234B40` | race countdown states | read | Fire `StartlightBegin`, `StartgateOpen`. |
| `0x280610`, `0x2804D8` | cue lists | skim | Fire handlers by hash, sounds, flags. |
| `0x144368` | — | read | Octree box query. |
| `0x2FBDF8`, `0x2FB9E0`, `0x2FDDE8`, `0x2FDFE8`, `0x2FF878` | natives 0, 3, 20, 21, 29 | read | Object, AnimObject, MultiSplineModifier, UV scroll, Hide. |
| `0x359A50`, `0x35A028`, `0x35A6E8`, `0x35A0C0` | MultiSplineModifier | read | Built, ticked, placed; its copies. |
| `0x344C88`, `0x344D10`, `0x344B10`, `0x344FB0` | spline by distance | read | A spline reference, the segment for a distance, its point and tangent, the length. |
| `0x341988`, `0x341A00` | AnimObject back and forth, once | read | |
| `0x341568`, `0x34D478`, `0x34DF10` | AnimObject construction | read | |
| `0x341810`, `0x341910` | AnimObject tick, loop | read | |
| `0x351000`, `0x3512C8`, `0x31B918` | track sample, matrix, sincos | read | sincos gives (sin, cos). |
| `0x350FD0` | — | read | Where an animation starts: the first channel's first segment's start (the AnimObject's time and start; its end is the model header's `+0x14`). |
