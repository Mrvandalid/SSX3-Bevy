# World scripts, second pass: the remaining natives and the runtime's small functions

The functions of the scripts area (`0x2F8000`–`0x30C000`) that [scripts.md](scripts.md) left skimmed (round of 2026-10-12): 122 functions, every one read as PLAN.md §4 asks (decompiled or disassembled, defaults and type tables read from the ELF, callers found with `code-calls`/`code-refs`). scripts.md's prose stays the reference for the VM, the events, the object classes and the runtime; [script-objects-1.md](script-objects-1.md) and [script-objects-2.md](script-objects-2.md) for the classes the natives make. This doc adds what each remaining native does and the runtime's small methods. Most of the natives here have no call site in the world's scripts (scripts.md, *Dead code*); a few that do are read differently from scripts.md (below, *What other docs get wrong*).

## The natives' frame

Every native has the shape `(result, count, args)`, `args` 16 bytes each (`+0x00` the parameter index, `+0x04` the value, `+0x0C` its type). On its first call it fills its own default block (a gp word or a word beside the block as the flag), copies the block to the stack (`0x3E615C`, a memcpy), and stores each argument at its index: when its type differs from the parameter's in the native's type table (2 a float, 1 an int) and the parameter is a float, the integer is converted (`cvt.s.w`); otherwise the word is copied as it is, so a float passed to an integer parameter keeps its bits (checked in `0x300140`'s disassembly; the decompile shows a conversion on both paths). Parameter 0, when it names an instance, is looked up as scripts.md says (the low byte the location, through the world's location table `[gp+0x16E0]`'s `+0x08`, its instance list `+0x1C` by the id's high 24 bits, the word >> 8 << 2); −1 is the current instance (`WScriptMan+0x290`). The result is nil (the 12 bytes at `0x4C8A98`) unless said: an integer (type 1, `0x226658`), a float (type 2, `0x226660`) or an integer kind (type 3, `0x226668`). "The scripts' rider" is the manager's first word, the index into the race's riders (`[gp−0x848]+0x84 → +0x0C → +0x28 + 4i`), its interface at `+0x6C0`. Several natives dereference an instance they didn't find (the object at `+0x0C` of a null pointer: 23, 17, 22, 24, 32, 33): with a bad id they read address 0xC; no script calls them.

## The natives

| Native | Address | Defaults (words), types | What it does |
|---|---|---|---|
| 4 AnimDelta | `0x2FAD88` | `0x4FAD90`: −1, 1, 0, −1.0, −1.0, 30.0, 0, −1.0, 0, 0, 0 (gp+0x2550); `0x445A70` (ints 0–2 and 8–10) | An AnimObject's record; on an instance without an object or whose object allows it (`object_make_check` with 2), a 0x70-byte AnimDelta (`animdelta_new(…, 1, instance, record)`). |
| 5 AnimCombo | `0x2FAF98` | `0x4FADC0`: −1, 1, 0, −1.0, 30.0, 30.0, 0, −1.0, 0, 0, 31.0, −1.0, 30.0, 0, (0); `0x445A98` | The same with check 3 and a 0x88-byte AnimCombo (`animcombo_new`; word 10 its start in frames, 11 its end, 12 its step, 13 its flags: script-objects-2.md). |
| 8 Conveyor | `0x2FB3E0` | `0x4FAE30`: −1, 100.0, then eleven 0; `0x445AF8` (word 0 int, 1–3 floats, 4–12 ints) | Check 0xF, a 0x48-byte Conveyor (script-objects-1.md). |
| 9 Counter | `0x2FB5F8` | `0x4FAE68`, three words | Check 7, a 0x24-byte Counter. |
| 10 Fence | `0x2FC948` | `0x4FAFB0`, four words | Only `object_make_check(object, 9, record)` on an instance that has an object (script-objects-1.md). |
| 11 FlexBridge | `0x2FCAF0` | `0x4FAFC0`, ten words (one from gp−0x3398) | Check 5, a 0xB0-byte FlexBridge. |
| 14 Floating | `0x2FB7D8` | `0x4FAE78`, eight words (one from gp−0x339C) | Check 0xE, a 0x7C-byte Floating. |
| 17 ParentModifier, the other way round | `0x2FD720` | `0x4FB138`: −1 (the follower, the current instance), −1 (the parent), 0, then the offset (0, 0, 0) | Native 18 with the roles swapped: parameter 0 is the **follower** and 1 the parent. Nothing without a parent; the parent's object must exist and not be a DeadNode (`+0x54` with 6), the follower's must take modifiers (`+0x84`); then `object_add_parent(follower's object, the parent instance, parameter 2 the model object, the offset)`. |
| 22 TexFlip | `0x2FE1D0` | `0x4FB218`: −1, 0, 0, 0, 2.0; `0x445E68` | On an object that takes modifiers, `object_add_texflip(object, record)` (script-objects-2.md, *TexFlip*). |
| 23 PositionModifier | `0x2FD480` | `0x4FB120`: −1, −1 (a rider), then an offset (0, 0, 0); `0x445D90` | On an object that takes modifiers, with parameter 1 a rider's index (not −1): `object_add_position(object, P)`, P = that rider's root (its interface's `+0x2C`) + the offset through the interface's `+0x34` matrix (the identity `0x4FEBA0` for a rider: backend-2.md). So it pins the instance to a rider's place as it is now. |
| 24 BoostModifier | `0x2FE390` | `0x4FB230`: −1, 1, 0, 0.1 (gp−0x3388), 20.0, 0, 0, 1.0; `0x445E80` | On an object that takes modifiers, `object_add_boostmod(object, record)` (script-objects-1.md, *BoostModifier*). |
| 32 | `0x300140` | `0x4FB538`: −1, 0; gp+0xB58 | The instance's object's end (`+0x114`) with parameter 1 when it is 0 or 1 (1: its event 4 may run); other values nothing. |
| 33 | `0x300310` | `0x4A5078`: −1 | The object's wrapped end (`+0x11C`). |
| 36 | `0x3009A0` | `0x4FB558`: −1, 0; gp+0xB80 | The script engine's NIS queue (`[gp−0x84C]`, channel 0): parameter 1 = 0: `nis_queue_by_hash(engine, 0, parameter 0, 3, −1, −1, −1)`, then `nis_prepare`; 1: `nis_queue(engine, 0, parameter 0, 3, 0, −1, −1, −1)`, then `nis_prepare`; 2: `nis_play(engine, 0, 1, 0)`; else nothing ([nis.md](nis.md)). |
| 41 | `0x301168` | `0x4FB5F0`: −1, 1 | Reads its parameters and does nothing. |
| 42, 43, 108 (the mode tests) | `0x3023A8`, `0x3024A0`, `0x302598` | gp+0x26C8, +0x26D8, +0x26E8: −1 each | An integer: `0x303AB8` (k < 4: `0x4461E8`[k] = the byte `0x535611`), `0x303B20` (k < 8: `0x4461F8`[k] = `0x535610`), `0x303B88` (k < 15: `0x446218`[k] = `0x535612`), the bytes signed; k out of range (−1 included, unsigned compares) false. Each first calls the back end's interface 0 and drops the answer. As scripts.md has it. |
| 45 | `0x3027E8` | `0x4FB640`: −1, 0 | `wscript_process_control(manager, parameter 0, parameter 1)`; nil. |
| 46 | `0x302A10` | gp+0x2718: −1 | `wscript_process_control(manager, parameter 0, 0)`: ends that process (−1 the current one). |
| 51 | `0x302900` | gp+0x2708: −1 | `wscript_mission_query(manager, parameter 0, 0, −1)` (ends a running mission); the answer dropped, nil. |
| 49 FloatRail | `0x2FF0B8` | `0x4FB438` (script-objects-1.md) | Check 0x14, a 0x80-byte FloatRail. |
| 70 SpringRail | `0x2FF310` | `0x4FB490`: −1; eight node instances −1; eight model objects −1; the mask 1; 0.5, 0.5, 1.0; `0x4460D8` (ints 0–17, floats 18–20) | Check 0x15; word 20 × 0.001 (gp−0x3374) before `springrail_new` (a 0x80-byte SpringRail): the push gain is in thousandths. |
| 53 | `0x301288` | gp+0x2650: −1 | An integer: with parameter 0 a group id (−1 gives 0), `0x30B7A8`: when the manager's challenge group (`+0x2C0`) has that id, `0x30C190`: **how many of its members are found** (`mission_found_count(be_interface 10, 0, the group's id)`, backend-2.md); else 0. |
| 56 | `0x3018B0` | gp+0x2680: −1 | The current process's task **with that id** started without ending the current one (`0x30A400` → `wscript_process_jump_task` `0x307BE8`); returns the integer 0. |
| 57 | `0x3019A8` | gp+0x2690: −1 | The current task ended (its end script) and the task with that id started (`0x30A428` → `wscript_process_goto_task` `0x307C80`); 0. |
| 60 | `0x3030A8` | none | A float: the scripts' rider's velocity's length (its interface's `+0x14`, all four components) in cm/s (native 59 gives cm a tick). |
| 62 | `0x3031B8` | none | An integer kind: the current process's current task's **id** (`0x307700`: task `+0x04` while the current index is below the count, else −1); −1 without a process. |
| 63 | `0x303220` | none | An integer: while the scripts' rider is on a rail (`rider_predicate` kind 4), the rail's id (the rail mode's object, machine `+0xB0`, its `+0x24`: [rails.md](rails.md)); else −1. **It takes no parameter.** |
| 66 | `0x301C70` | gp+0x26B0: −1 | Calls an empty function (`0x303AB0`) with parameter 0; nil. |
| 72 | `0x303BF0` | none | An integer: 1 when the scripts' rider is a person's (its interface's `+0x4C` xor 1), 0 for an AI rider or none. |
| 75, 76, 98 (requests) | `0x303E28`, `0x303F38`, `0x303D18` | `0x4FB6A8`: 0, **0**; `0x4FB6B8`: 0, −1; `0x4FB698`: 0, −1 | The one-tick requests (scripts.md): `0x30B200`, `0x30B218`, `0x30B1E8` with the two parameters. |
| 78 | `0x3033D8` | gp+0x2750: −1 | `wscript_event_field(manager, the payload, parameter 0)` as an integer (scripts.md). |
| 79 | `0x3034D8` | gp+0x2760: −1 | **Native 50's mapping**, not the kind itself: parameter 0–18 → `rider_predicate` kinds 3, 2, 4, 0, 1, 5, 6, 7, 17, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18 (its jump table `0x489170`, checked in the disassembly); outside 0–18, 0. So its common parameter 9 asks kind 8 (the trick object's `+0x198`), not a nose press. |
| 80 | `0x303718` | `0x4FB670`: −1, −1 | With an instance: mode 0 `crowd3d_add(manager [gp+0xF18], the instance's id)`, 1 `crowd3d_remove`; nil (no script calls it, so the 3D crowds stay empty). |
| 81 | `0x304048` | `0x4A51F0`: −1 | With an instance (the current one by default): the height request (`0x30B230`) with the scripts' rider. |
| 82 | `0x3041D0` | `0x4A5200`: −1 | The game-mode manager's (`[gp−0x848]+0xC0`) current handler's `+0x3C` (`0x238428`, the handler from `0x536068`) with the scripts' rider and parameter 0. |
| 83 | `0x3042E0` | `0x4FB6C8`: seventeen 0; `0x446250` | Sixteen parameters packed into a trick descriptor (8 bytes: parameters 0–8 into bits 0–2, 3–6, 7–9, 10–11, 12–15, 16–18, 19–21, 22–27, 28–31; 9–13 into 32–34, 35–41, 42, 43–49, 50–51; **15 into 52–55 and 14 into 56–58**), then the request `0x30B248`. |
| 84 | `0x3046A8` | `0x4FB710`: −1, 1.0 | On an object that takes modifiers (a wrapper), its `+0x24` = parameter 1 (`object_set_24` `0x355340`): the float the wrapper's draws pass to `gfx_draw_model` in `$f12` (`0x355D60`, `0x3560D0`; 1.0 from `wrapper_new`). |
| 85 | `0x304860` | gp+0x27A8: −1 | `replay_hook_script(the race's replay [gp−0x848]+0x84 → +0x28, the scripts' rider, parameter 0)` ([data-2.md](data-2.md)). |
| 86 | `0x304978` | gp+0x27B8: −1 | A float: the scripts' rider's root's z less the instance's place's z (`+0x48`); 0 without an instance or a rider. (Not "two floats from the object's `+0x2C`".) |
| 89 | `0x304D18` | `0x4FB730`: 0, 0 | Reads its parameters and does nothing. |
| 100 | `0x306028` | `0x4FB938`: 0, 0 | The back end's interface 7 asked (`be_interface`, answer dropped); unless a network game (`0x534530`), the message centre opened with parameters 0 and 1 (`0x1E3558`, [ui.md](ui.md)). |
| 102 | `0x306310` | gp+0x2828: −1 | The instance out of the danger list (`0x101888` on the riders' manager, `[gp−0x848]+0x84 → +0x0C`'s `+0xA8`, with its id). |
| 103 | `0x306498` | `0x4FB958`: −1, 0 | `danger_touch_add(the riders' manager, &the instance's id, parameter 1)` ([race.md](race.md)). |
| 104 | `0x306630` | gp+0x2838: −1 | `danger_touch_remove(the riders' manager, &the instance's id)`. |
| 109 | `0x301558` | gp+0x2670: −1 | An integer: the instance's object's `+0xFC` (an AnimCombo's direction, 1 or −1), 0 without an instance or object. |

## The attached emitters' type units (`0x2F8D20`–`0x2FAB40`)

`fx_attached_types_init_a` and `_b` (`0x2F80D8`, `0x2F9560`, effects.md) each sit in a translation unit of their own with the same helpers: an empty function (`0x2F8D20`, `0x2FA320`, called by `fx_attached_types_free`), a varargs stub that returns its first argument (`0x2F8D28`, `0x2FA328`), a static initialiser (`0x2F8D68`, `0x2FA368`, `(construct, 0xFFFF)`) and its global constructor (`0x2F9540`, `0x2FAB40`, from the constructor table, calling it with 1). The initialisers fill `0x4FA690`–`0x4FAA0C` and `0x4FAA10`–`0x4FAD8C` with vectors (1.0, 0.5, 0 and constants from gp−0x370C…−0x35FC): **nothing reads either block** (no load through a `lui` pair, no pointer to them in the ELF, checked over the whole executable): a header's static data emitted in both units. They are not the natives' default blocks (scripts.md): each native fills its own on its first call.

## Missions (`WScriptMission`, vtable `0x4893A0`)

- `wscript_mission_destroy` (`0x306EF0`, `+0x0C`): its vtable `0x4893A0` at `+0x5C`, then the process destructor with the flags.
- `wscript_mission_start` (`0x306F18`, `+0x24`): `rider_mission_started` on the scripts' rider (the manager's first word), then `wscript_process_start`.
- `wscript_mission_out_of_stages` (`0x306F68`, `+0x14`): only while it is in the running list (`0x30B5C0`): its end (`+0x34`), its completed (`+0x94`), then the mission's success sound (`sound_mission_success(sound_object())`).
- `wscript_mission_restart` (`0x306FD8`, `+0x8C`): when running (state 2) its end; then its start.
- `wscript_mission_completed` (`0x307030`, `+0x94`): through the back end's mission interface (10) and the challenge's id (`+0x20`): not yet done in the save (`charsave_big_challenge_done`) → marked done (bit 3) and the reward taken (the challenge's money index, `challenge_short_18`, through `0x151220`, the economy's interface 11: 2,000, 4,000 or 6,000; [challenges.md](challenges.md)); `rider_mission_done(the scripts' rider, the current peak, the reward)`; then the next challenge (`challenge_word_1c`): none (−1) → its success script (`+0x6C`, the record's `+0x44`) if any; else this one's bit 4 (offered) cleared, the success script, and if the next is available its bits 0 off, 1 and 4 on (offered next). Last `challenges_put_away`, `wscript_mission_to_idle` (`0x309828`) and the replay reset and restarted.
- `wscript_mission_failed` (`0x3071E8`, `+0x9C`, wscript_mission_query kind 5): bit 2 (tried) set if not yet; its fail script (`+0x70`, the record's `+0x48`) if any, else its put-away (`+0xA4`, `0x307290`); then, if running, `wscript_process_stop` (no end script).
- Its `+0x60` is the record's `+0x50` and `+0x64` the constructor's fifth argument (`wscript_mission_new`). Its `+0x1C` (`0x30D1A8`) answers 1 ("a mission"), a plain process's (`0x30D100`) 0.

## Processes and tasks

- `wscript_process_destroy` (`0x307460`): vtable `0x4894E0`; the tasks (`+0x14`, a counted array) destroyed last first (each task's vtable at `+0x40`, `+0x0C` with 0) and freed; the local table (`+0x1C`) released; freed on bit 0.
- `wscript_process_task_id` (`0x307700`): the current task's id or −1 (native 62).
- `wscript_process_jump_task` (`0x307BE8`, `(process, id)`): finds the task with that id (`+0x04`); a current task is set to state 3 **without its end script**; the found one becomes current and starts (`+0x24`).
- `wscript_process_goto_task` (`0x307C80`): the same, but the current task's end (`+0x34`) runs its end script.
- `wscript_process_save` (`0x307D60`, `(process, stream)`): the first 0x10 bytes (state, task count, current task, …), a flag for the local table and the table (`luno_table_save` with the location's script block, `wscache_block` of `+0x24`), then each task's 4-byte state (`wscript_task_save` `0x308488`). `wscript_process_load` (`0x307E40`) the reverse: the table released and made again (8 slots) when the flag says so; each task's state (`wscript_task_load` `0x3084C0`).

## The manager (`WScriptMan`)

- `wscriptman_destroy` (`0x308600`): vtable `0x489570` at `+0x494`; the location tables released; `[gp+0xD00]` = 0; an empty loop over the challenge group; the three process lists freed (`0x30AD90` with 2: each process destroyed, the list's own memory kept); freed on bit 0.
- `wscript_tables_release` (`0x308770`): the fifty location tables (`+0x3CC` + 4 × location, 0–49) released and zeroed.
- `wscript_tables_make` (`0x3087C8`): released, then a table (`wscript_table_make` `0x3088A0`, 64 slots) for each location of the world's zone table (`zones_location_count`) whose record (the world's `+0x04 → +0x04`, 12 bytes a location) has its state halfword ≥ 2 and its word `+0x08` set: **only loaded locations with scripts get one** (scripts.md: "every location"). `0x308880` calls `wscript_table_make` for one.
- `wscript_lists_clear` (`0x308C60`): the running, next-tick and idle lists emptied, each process destroyed (`0x30AEE0`).
- `wscript_location_drop` (`0x308C98`, `(manager, location)`): every process whose location (`+0x24`) is it, in all three lists, **destroyed** (`0x30AE10`), and the location's table released. `wscript_location_unload` (`0x308D08`): that, then the location's script cache slot cleared (`wscache_slot_clear`).
- `wscript_process_delete_by_id` (`0x309340`, unreferenced): found in the running, next or idle list, unlinked and destroyed. `wscript_process_unlink` (`0x309418`, unreferenced): out of whichever list holds it.
- `wscript_mission_to_idle` (`0x309828`): a mission in the running list moved to the idle list (its state left as it is); the challenge under way (`+0x2A0`) −1.
- `wscript_call_with_instance` (`0x309A48`, `(manager, script ref, instance)`, from `0x2D17A0`): the instance made current; the script (`world_script_by_id`) called with its location's table (`+0x3CC` + 4 × the ref's first byte) as register 0; the current instance put back; the result released.
- `wscript_wants_activation` (`0x30A038`): 1 for an instance that has an object; without one, 1 only when its location's state halfword is 3 and it has an event-1 or event-3 script (`0x309F98`, `0x30A010`); else 0.
- `wscript_instance_left` (`0x30A188`, from `world_activate`): without an object, its event-3 script if it has one; with one, the object's `+0xA4` asked: yes → the object's `+0xB4` with the instance; no → unless the object is a DeadNode (type 6), the event-3 script of the object's instance if it has one, else the object's wrapped end (`+0x11C`).
- `wscript_current_mission` (`0x30ABE0`): the current process (`+0x2A4`) when it is a mission (`+0x1C`), else none.

**The process lists** (`+0x2B4` idle, `+0x2B8` running, `+0x2BC` next; linked through `+0x18`): `0x30AD80` init (empty), `0x30AD90` free (each destroyed, then the list on bit 0), `0x30AE10` destroy those of a location, `0x30AEE0` clear (pop and destroy each), `0x30AF30` pop, `0x30AF50` count, `0x30AF88` and `0x30AFE8` push at the head, `0x30AF98` append, `0x30AFF8` remove (1 when found), `0x30B048` find by id (`+0x20`), `0x30B078` by a name's hash (`name_hash` `0x317398`), `0x30B0B0` a mission by id (−1 none), `0x30B118` a mission by name, `0x30B150` contains, `0x30B180` a mission by id in the running, idle or next list.

**The mission's results** (`+0x2AC`; each first stops the playback, `[gp−0x848]+0x84 → +0x34`'s `0x26CB20`, and keeps the challenge in `+0x2B0`), for `challenge_end` ([challenges.md](challenges.md)):
- `0x30B268` (overlay 29's Yes): the replay reset; result 1.
- `0x30B2B8` (unreferenced): the replay reset; if the mission's playback prepares (`playback_mission_prepare`), result 5 and 1, else 0.
- `0x30B330` (unreferenced): the playback cleared (`0x26C8D8`); result 6.
- `0x30B380` (No or back): cleared, the replay reset and restarted, the scripts' rider frozen (`0x1235F8`: state 9, physics mode 3); the challenge −1; result 3.
- `0x30B420` (Yes with a mission running; overlay 30's Yes): reset and restarted; result 2.
- `0x30B480` (the yes/no overlay): as `0x30B380`; result 4.
- `wscript_mission_abort` (`0x30B520`, from the race and native 67): with a challenge under way, the running mission with that id stopped without its end script, the challenge −1, result 0, `+0x2B0` −1; then **every running process** goes to the idle list with its state 0; the statistics reset (`0x30C4B8`).
- `wscript_special_mission_running` (`0x30B5E8`): whether a running mission has `+0x60` = 2 (partly read: what kind 2 of the record's `+0x50` is isn't traced).
- `wscript_group_found_count` (`0x30B7A8`, native 53): the challenge group's found count when its id matches (one group, `+0x2C0`, 0x10C bytes).

**Saved state** (for the replays' snapshots, `0x26D540`, `0x26D918`): `wscriptman_save` (`0x30B838`): the first 0x28C bytes, the challenge group (`0x30C3F0`), the running and next lists (`wscript_list_save` `0x30B9A8`: the count, then per process its id and `wscript_process_save`), the number of location tables and each (its index, `luno_table_save`). The idle list isn't saved. `wscriptman_load` (`0x30BA48`): the bytes, the group (`0x30C428`), every running and next process back to the idle list (state 0), the two lists rebuilt from the stream (`wscript_list_load` `0x30BC10`: each id found in the idle list, removed, loaded and appended; no check that it was found), every table cleared, the saved ones loaded; the current task, instance, touch record, payload and process cleared.

**The gate test** (`wscript_gate_test` `0x30BCE8`, from `native_gate_sound`; `(manager, previous, gate, next)`, instance ids, −1 none): 1 when the scripts' rider touches the gate (its interface's `+0x1C` with the gate). Otherwise, with P the rider's root: with a previous gate, it has strayed back when |P − previous| > 1.1 × |gate − previous| (gp−0x336C); without one, when |P − gate| > 1.5 × |next − gate|. Not strayed: 0. Strayed, the second test: with a next gate, |P − gate| > 1.1 × |next − gate| (gp−0x3368) gives −1; without one, |P − gate| > 1.5 × |gate − previous| gives −1; else 0. The distances are over all four components (the places' w is 1, so it cancels).

## What other docs get wrong

- scripts.md: native 63 takes no parameter and returns the rail's id while grinding, −1 otherwise; native 79 maps its parameter as native 50 does (so "79 passes theirs, mostly 9" means kind 8, not 9); natives 56 and 57 take a task's **id**, not an index, and 62 returns the current task's id; native 53 returns the challenge group's found count ("a group member's place"); native 86 returns the rider's height above the instance ("two floats from the object's `+0x2C`"); native 60 is the rider's speed in cm/s; native 75's second default is 0, not −1; `0x309340` deletes a process, it doesn't move one; the location tables are made only for loaded locations with scripts; `0x2F8D68`/`0x2FA368` fill dead data, not the natives' defaults; `0x30A038` also says yes for an instance with an object.
- anim.md's row `0x30C190` ("the challenge group done: reported to the back end"): it only asks `mission_found_count` and returns it.

## For the port

- `ssx3_script::world::mission` (`Runtime`'s natives): natives 79 (through native 50's table), 63 (the rail's id while grinding, `MissionRider::rail`), 62 (the task's id, a kind) and 75's default ported (2026-10-12).
- Natives 56 and 57 (task jumps by id, with or without the end script), 45, 46, 51, 53, 60, 72, 86, 100 and 102–104 aren't ported; none but 53, 56, 57 and the requests has a call site (scripts.md, *Dead code*).
- `wscript_mission_abort` is ported (`Missions::stop_all`, from the retry's, transport's and teleport's enters: `ssx3_hud::flow::Event::MissionAbort`, 2026-10-12). The manager's save and load for the replays' frames are ported as far as the port's frames go (`ssx3_race::scripted::Scripts::saved` and `load`: the tables copied as `luno_table_save`/`luno_table_load` make them, entries a head hid back in view; the missions by `Missions::load`, the idle list and what lies past `+0x28C` kept as they are now); the rest of a frame is the port's whole state ([deviations](../deviations.md), *Replays*). The gate test (native 107) is ported (`Runtime::gate_test`, 2026-10-12).
- Activation's two ends are ported (2026-10-12): `wscript_wants_activation` collects instances with an object too, the new and the leaving instances of every location sorted together by their id word (`Scripts::tick_all`, `sort_by_id`), `instance_activate` and `wscript_instance_left` (`Runtime::instance_activate`, `instance_left`, `wrapped_end`). The objects' wrapped ends, read from their vtables' `+0x11C` (`elf-words`): `object_wrapped_end` for Object, AnimObject, AnimTeeter, AnimDelta, Particle, Flag, Boost and RestoreNode; stubs for Hide (`0x360568`) and DeadNode (`0x360520`); MeshAnim `0x352248`, Debounce `0x3428A0` (with its count ≥ 0: parameter 2 = 0 destroyed with a DeadNode in its place, else destroyed, its flags left), DeadFade `0x350758`, AnimCombo `0x358B90`. The `+0xA4`/`+0xAC`/`+0xB4` of every non-wrapper class are `0x360410`–`0x360420`, each returning 0. The MultiSplineModifier's hold count (`+0x34`) isn't read by its tick (`0x35A028`); who reads it (the wrapper's `+0xBC`) isn't traced. `meshanim_end` (`0x3521D0`, checked again): parameter 1 = 2 destroys the object without putting the instance's flags back.
- The dead natives (4, 5, 8–11, 14, 17, 22–24, 32, 33, 36, 41, 49, 66, 70, 80, 82, 84, 85, 89, 109) need nothing.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2F8D20`, `0x2FA320` | — | read | Empty (the type units' frees). |
| `0x2F8D28`, `0x2FA328` | — | read | Return their first argument (varargs stubs). |
| `0x2F8D68`, `0x2FA368` | — | read | Static data nothing reads (above). |
| `0x2F9540`, `0x2FAB40` | — | read | Their global constructors. |
| `0x2FAD88` | `native_animdelta` | read | Native 4. |
| `0x2FAF98` | `native_animcombo` | read | Native 5. |
| `0x2FB3E0` | `native_conveyor` | read | Native 8. |
| `0x2FB5F8` | `native_counter` | read | Native 9. |
| `0x2FB7D8` | `native_floating` | read | Native 14. |
| `0x2FC300` | `native_deadfade` | read | Native 71: check 0x16, a 0x3C-byte DeadFade (`deadfade_new(…, 1, instance, record, 0)`); defaults `0x4FAF10`, five words. |
| `0x2FC948` | `native_fence` | read | Native 10. |
| `0x2FCAF0` | `native_flexbridge` | read | Native 11. |
| `0x2FD480` | `native_position` | read | Native 23. |
| `0x2FD720` | `native_follow` | read | Native 17. |
| `0x2FE1D0` | `native_texflip` | read | Native 22. |
| `0x2FE390` | `native_boostmod` | read | Native 24. |
| `0x2FF0B8` | `native_floatrail` | read | Native 49. |
| `0x2FF310` | `native_springrail` | read | Native 70. |
| `0x300140` | `native_object_end` | read | Native 32. |
| `0x300310` | `native_object_wrapped_end` | read | Native 33. |
| `0x3009A0` | `native_nis` | read | Native 36. |
| `0x301168` | `native_41` | read | Native 41: nothing. |
| `0x301288` | `native_group_found` | read | Native 53. |
| `0x301558` | `native_object_direction` | read | Native 109. |
| `0x3018B0` | `native_task_jump` | read | Native 56. |
| `0x3019A8` | `native_task_goto` | read | Native 57. |
| `0x301C70` | `native_66` | read | Native 66: nothing. |
| `0x3023A8`, `0x3024A0`, `0x302598` | `native_mode_test_b`, `native_mode_test_a`, `native_mode_test_c` | read | Natives 42, 43, 108. |
| `0x3027E8` | `native_process_control` | read | Native 45. |
| `0x302900` | `native_mission_end` | read | Native 51. |
| `0x302A10` | `native_process_end` | read | Native 46. |
| `0x3030A8` | `native_rider_speed_cms` | read | Native 60. |
| `0x3031B8` | `native_task_id` | read | Native 62. |
| `0x303220` | `native_rail_id` | read | Native 63. |
| `0x3033D8` | `native_event_field` | read | Native 78. |
| `0x3034D8` | `native_rider_is_b` | read | Native 79. |
| `0x303718` | `native_crowd3d` | read | Native 80. |
| `0x303BF0` | `native_rider_is_person` | read | Native 72. |
| `0x303D18`, `0x303E28`, `0x303F38` | `native_request_score`, `native_request_count`, `native_request_timer` | read | Natives 98, 75, 76. |
| `0x304048` | `native_request_height` | read | Native 81. |
| `0x3041D0` | `native_gamemode_hook` | read | Native 82. |
| `0x3042E0` | `native_request_trick` | read | Native 83. |
| `0x3046A8` | `native_object_fade` | read | Native 84. |
| `0x304860` | `native_replay_hook` | read | Native 85. |
| `0x304978` | `native_rider_height` | read | Native 86. |
| `0x304D18` | `native_89` | read | Native 89: nothing. |
| `0x306028` | `native_message` | read | Native 100. |
| `0x306310` | `native_danger_remove` | read | Native 102. |
| `0x306498` | `native_danger_touch_add` | read | Native 103. |
| `0x306630` | `native_danger_touch_remove` | read | Native 104. |
| `0x306EF0` | `wscript_mission_destroy` | read | Vtable, the process destructor. |
| `0x306F18` | `wscript_mission_start` | read | The rider told, the process started. |
| `0x306F68` | `wscript_mission_out_of_stages` | read | End, completed, the success sound. |
| `0x306FD8` | `wscript_mission_restart` | read | End when running, start. |
| `0x307030` | `wscript_mission_completed` | read | Save bits, reward, the next challenge, put away, idle, replay. |
| `0x3071E8` | `wscript_mission_failed` | read | Tried bit, fail script or put away, stop. |
| `0x307460` | `wscript_process_destroy` | read | Tasks, table, freed. |
| `0x307700` | `wscript_process_task_id` | read | The current task's id or −1. |
| `0x307BE8` | `wscript_process_jump_task` | read | By id, the current one ended silently. |
| `0x307C80` | `wscript_process_goto_task` | read | By id, the current one's end script. |
| `0x307D60`, `0x307E40` | `wscript_process_save`, `wscript_process_load` | read | Header, table, the tasks' states. |
| `0x308488`, `0x3084C0` | `wscript_task_save`, `wscript_task_load` | read | Four bytes: the state. |
| `0x308600` | `wscriptman_destroy` | read | Tables, global, lists, freed. |
| `0x308770` | `wscript_tables_release` | read | The fifty tables. |
| `0x3087C8` | `wscript_tables_make` | read | One per loaded location with scripts. |
| `0x308880` | — | read | `wscript_table_make` for one location. |
| `0x3088A0` | `wscript_table_make` | read | A 64-slot table, the old one released. |
| `0x308C60` | `wscript_lists_clear` | read | All processes destroyed. |
| `0x308C98` | `wscript_location_drop` | read | Its processes destroyed, its table released. |
| `0x308D08` | `wscript_location_unload` | read | That and its cache slot. |
| `0x309340` | `wscript_process_delete_by_id` | read | Unreferenced. |
| `0x309418` | `wscript_process_unlink` | read | Unreferenced. |
| `0x309828` | `wscript_mission_to_idle` | read | Running to idle; no challenge. |
| `0x309A48` | `wscript_call_with_instance` | read | A script with its location's table, the instance current. |
| `0x30A038` | `wscript_wants_activation` | read | Has an object, or a loaded location and event 1 or 3. |
| `0x30A188` | `wscript_instance_left` | read | Event 3 or the object's leave. |
| `0x30ABE0` | `wscript_current_mission` | read | The current process if a mission. |
| `0x30AD80`, `0x30AD90`, `0x30AE10`, `0x30AEE0`, `0x30AF30`, `0x30AF50`, `0x30AF88`, `0x30AF98`, `0x30AFE8`, `0x30AFF8`, `0x30B048`, `0x30B078`, `0x30B0B0`, `0x30B118`, `0x30B150`, `0x30B180` | `plist_init`, `plist_free`, `plist_destroy_location`, `plist_clear`, `plist_pop`, `plist_count`, `plist_push`, `plist_append`, `plist_push_b`, `plist_remove`, `plist_find`, `plist_find_by_name`, `plist_find_mission`, `plist_find_mission_by_name`, `plist_contains`, `wscript_find_mission` | read | The process lists (above). |
| `0x30B268`, `0x30B2B8`, `0x30B330`, `0x30B380`, `0x30B420`, `0x30B480` | `wscript_result_start`, `wscript_result_playback`, `wscript_result_playback_end`, `wscript_result_quit`, `wscript_result_retry`, `wscript_result_fail` | read | The results 1, 5, 6, 3, 2, 4. |
| `0x30B520` | `wscript_mission_abort` | read | The mission stopped; every running process to idle. |
| `0x30B5E8` | `wscript_special_mission_running` | partly read | A running mission with `+0x60` = 2 (the record word's meaning not traced). |
| `0x30B7A8` | `wscript_group_found_count` | read | Native 53's. |
| `0x30B838`, `0x30B9A8` | `wscriptman_save`, `wscript_list_save` | read | Saved state. |
| `0x30BA48`, `0x30BC10` | `wscriptman_load`, `wscript_list_load` | read | Restored state. |
| `0x30BCE8` | `wscript_gate_test` | read | 1 touching, −1 strayed, else 0. |
