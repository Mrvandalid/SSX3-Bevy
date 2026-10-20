# Script objects, first half (`0x340E30`–`0x357F30`)

The functions of the script-object area that the second pass of [scripts.md](scripts.md) skimmed, read in full (2026-10-12). The classes themselves, their natives and what the riders meet are in [scripts.md](scripts.md) (*The object classes*, *Modifiers*); this doc adds what the skimmed functions do, class by class. Field offsets are from the start of the class's own allocation unless said otherwise.

**The stream** every load and save takes is an object with a vtable of 8-byte entries (an adjustment, then the function): `+0x0C` write (buffer, length), `+0x14` read (buffer, length), `+0x1C` read a reference (an instance or object, returned), `+0x24` read a quadword (returned as a pointer), `+0x2C` write a reference. A class's load is its constructor from a stream: it runs its base's load, sets its vtable and reads its own fields back as raw bytes; its save (vtable `+0x64`) writes its base's then the same bytes. They are what `world_object_load` and the save states use (the replays); no class's load or save changes anything a race sees.

**Rider interfaces** (`0x2D1818` the count, `0x2D1830` interface k): `+0x14` the rider's velocity (a pointer to a quadword), `+0x1C` whether the rider's last query touched an instance, `+0x24` add a velocity. `0x2D1998` is the tick (the game manager's `+0x14`, 1/60 s).

## The collision module's initialiser

`0x340E30` runs the collision module's static initialiser (`0x33FBA0` with 1 and 0xFFFF: construct, all priorities), from the start-up table.

## Boost (type 8, vtable `0x490E50`)

Fields: `+0x20` the direction, `+0x30` the speed, `+0x34` the factor, `+0x38` the time in ticks, `+0x3C` the time left, `+0x40` the mode. Load and save carry those 0x30 bytes after the object base. **Set property** (`+0x124`, `0x3414F8`, not a function in Ghidra): key 1 starts the time again (`+0x3C` = `+0x38`); other keys nothing. No world script sets a Boost's property.

## The animated objects (AnimObject, AnimTeeter, the animated base)

An **AnimObject** is 0x1C bytes of its own, then the animated base A at `+0x1C` (0x14 bytes of its own, then a wrapper at A`+0x14`, whose object part begins at A`+0x14` and whose vtable sits at A`+0x20`); its object vtable is at `+0x3C` (`0x490480`), its flags at `+0x42`. An **AnimTeeter** has 0x30 bytes of its own, A at `+0x30`, its vtable at `+0x50` (`0x490268`), its flags at `+0x56`.

- **The animated base's load** (`anim_base_load` `0x34D590`): the wrapper's load (`0x354DA0`), the base vtable `0x490638`, an array of the model's object count (the instance's entry `+0x80`, its `+0x04`) × 0x40 bytes for the posed matrices (A`+0x44`), the animators built again from the model (`0x34DF10`), A's 0x14 bytes read, then 4 bytes read into a scratch word and dropped, and the pose sampled (`anim_sample_all`). Its save (`anim_base_save` `0x34DEA0`) writes the wrapper's (`wrapper_save` `0x3565F8`), the 0x14 bytes, and 4 bytes of an uninitialised stack word (what the load drops).
- **Its destructor** (`anim_base_destroy` `0x34D670`): the matrices freed, the animators (an array of 0xD0-byte records at A`+0x48`, its count in the word before it, each with its own vtable at `+0x84`) destroyed last to first and the array freed, the motion table (A`+0x4C`) freed, then the wrapper's destructor (`0x354E88`); freed itself when bit 0 of the flags is set.
- **AnimObject**: load (`animobj_load` `0x341748`: the base's load, its vtable, its 0x1C bytes, the object flagged moved), destructor (`animobj_destroy` `0x3417B8`: the base's destructor, freed with bit 0), save (`animobj_save` `0x341C18`). Its end (`+0x114`, `animobj_end` `0x341A90`): with the argument set, the instance's event-4 script (`object_event4` `0x34F788` → `script_event4` with the instance `+0x18`), else nothing; the object stays either way. `animobject_tick` (`0x341810`, its `+0x7C`) calls it with 1 on the step a once-through animation becomes done, after that step's event 5 (if the object is still there), and returns 0 then (ported 2026-10-13; Snow Jam's timer fireworks stop their trails from it, native 69).
- **AnimTeeter**: load (`teeter_load` `0x341DB0`, the same with 0x30 bytes, flagged moved) and save (`teeter_save` `0x3421E0`).

## BoostModifier (vtable `0x490208`; unused)

The modifier form of the Boost (native 24, which no world script calls). Built by `boostmod_new` (`0x342230`) from native 24's record: `+0x00` alive (1), `+0x04` the vtable, `+0x10` the direction (record `+0x14`–`+0x1C`), `+0x1C` 0, `+0x20` the speed (record `+0x10` × 100), `+0x24` the factor (`+0x0C`), `+0x28` the time in ticks (`+0x08` × the game manager's rate, 60), `+0x2C` the time left (the time in mode 1, else 0), `+0x30` the mode (`+0x04`), `+0x40` the instance. Its vtable: `+0x14` tick, `+0x1C` set property (`0x342648`, not a function in Ghidra: key 600 starts the time again), `+0x34` save, `+0x3C` push, `+0x44` scale, `+0x4C` and `+0x54` stubs (`0x360F88`, `0x360F90`).

- **Tick** (`boostmod_tick` `0x342348`): alive cleared, then set again in mode 0; the time left counts down and keeps it alive while above 0; the `+0x4C` stub; in mode 1, or once no time is left, every rider whose interface says it touches the instance keeps it alive and is pushed (`+0x3C`), or scaled (`+0x44`) for a negative factor; then the `+0x54` stub. So mode 0 lives for ever, mode 1 while its time lasts or a rider is in it, others only while a rider is in it. The ModifierBlock drops it once it isn't alive (`modblock_tick`).
- **Push** (`boostmod_push` `0x342550`): short = speed − v · d; when short > 0, the rider's velocity gains d × short × factor × tick (no one-way mode, unlike the Boost's).
- **Scale** (`boostmod_scale` `0x3424A8`): the velocity gains v × (factor + 1) × tick.
- Load (`boostmod_load` `0x3422D0`: alive 1, the 0x30 bytes at `+0x10`, the instance by reference) and save (`boostmod_save` `0x342668`: the modifier's first word by `modifier_save_word` `0x357F80`, the 0x30 bytes, the instance). The save writes four bytes more than the load reads back; whatever reads the saved modifiers takes that word first.

## Debounce (type 0, vtable `0x490060`)

`+0x2C` the count (ticks) and `+0x30` what follows (parameter 2). Load (`debounce_load` `0x3427D8`: the wrapper's load, then the two words), save (`debounce_save` `0x342A70`), set property (`0x342940`: the wrapper's, `wrapper_set_property` `0x3565D0`, with its arguments).

Its vtable is a wrapper's but for the count, the ends and the touch (read 2026-10-14 from the words at `0x490060`): `+0x14` `wrapper_tick` (`0x355C60`), `+0x24` the wrapper's draw (`0x355D60`), `+0x7C` `debounce_count` (`0x342850`), `+0x84` takes modifiers (`0x360898`, yes), `+0xA4`/`+0xAC` the wrapper's activation hooks (`0x3566B8`, `0x356710`, as Object's), `+0x114` `debounce_end`, `+0x11C` `debounce_wrapped_end`, `+0x12C` restart a stub (`0x3604A0`: a second native 1 on it does nothing), `+0x144` touch a stub (`0x360FC0`). So a Debounce is the instance's object in group 1's list, a modifier native given its instance attaches to it, and its modifiers tick before its count (ported: `ObjectKind::Debounce`).

## Conveyor
 (type 15, vtable `0x48FEE0`; unused)

Native 8 (`0x2FB3E0`; defaults `0x4FAE30`: 0 the instance, 1 a speed 100, 2 and 3 a scroll 0, 4–11 a byte per model object, 0) makes one (0x48 bytes) on an instance without an object or whose object allows it (`object_make_check` with 0xF). `conveyor_new` (`0x342AD8`): `+0x1C` the speed, `+0x20`–`+0x27` the eight bytes, `+0x38`/`+0x3C` the scroll rates, `+0x40`/`+0x44` the scroll (0); the instance's drawing goes to the object (2 off, 4 on).

- **Tick** (`+0x14`, `conveyor_tick` `0x342FB0`, not a function in Ghidra): the scroll u, v gain their rates; each wraps by 1 when past ±1.
- **Draw** (`+0x24`, `conveyor_draw` `0x343050`): only when the instance's location (`+0x7D`) is none, or is a location of kind 6 whose entry for `+0x7E` holds 3. The renderer's view test (`[gp+0x2B10]`'s `+0x10D8`, `+0x2EC`) of the instance's box (`+0x60`–`+0x74`) under its `+0x15C` matrix; unless it says 1 (outside), the instance is drawn (`+0x304`, flags 2) with the identity (`0x4FEBA0`) whose translation's x and y are the scroll: a texture matrix.
- **A rail's motion** (`+0x154`, `conveyor_rail_motion` `0x342BF8`): for a hit on model object k ≥ 0 (the hit's `+0x5C`), object k's matrix in the world (its local matrix times each parent's, up the model's object table, `+0x80` → `+0x08`, 0x10 bytes each: the parent index `+0x00`, the matrix `+0x0C`; then times the object's matrix, vtable `+0xC4`). With k's byte 0, a belt: the axis is that matrix times Y (`0x4FEB50`), normalised, crossed with the hit's `+0x10`, × the speed, added to the hit's velocity `+0x20`. Otherwise a wheel: with r = the hit's point − the matrix's translation, ω = the hit's `+0x10` × speed / |r|, the velocity gains r × ω and the turn `+0x30` ω.
- Load (`conveyor_load` `0x342B98`) and save (`conveyor_save` `0x3431E0`): the 0x2C bytes from `+0x1C`.

## Counter (type 7, vtable `0x48FD60`; unused)

Native 9 (`0x2FB5F8`; defaults `0x4FAE68`: 0 the instance, 1 a count, 3) makes one (0x24 bytes) where `object_make_check` with 7 allows. `counter_new` (`0x343230`): `+0x1C` the count left (parameter 1, as a short), `+0x20` a mask (0).

- **Tick** (`counter_tick` `0x3432E8`, not a function in Ghidra): when the count reaches exactly 0 it becomes −1 and the object's end runs (`+0x114` with 1); so it ends once.
- **Set property** (`counter_set_property` `0x343330`, not a function in Ghidra; the value a float): the value 1–10 names a bit (1 << (value − 1)), anything else none (0). Key 500 counts when the bit isn't yet in the mask, adding it (a value outside 1–10 counts every time); key 501 counts only in order: the bit is added and counted when it isn't in the mask and either the value is 1 or the bit before it is in; key 502 counts unconditionally. Counting takes one from the count while it is above 0. Other keys nothing.
- Load (`counter_load` `0x343288`) and save (`counter_save` `0x3434E0`): the two words.

## CrowdMan3d (`[gp+0xF18]`; never filled)

Five slots of 500 bytes, one per crowd model. A slot: `+0x00` its member count, `+0x04` the instance it was built from, `+0x08` the model's id (the entry's first word >> 8; −1 free), `+0x0C` 32 pairs (a member's instance id, −1 none; its texture frame), `+0x10C` the animator count, `+0x110` the material count, `+0x114` the frames of the first animated material, `+0x118` a material table for the draw (0xC4 bytes: the count, then per material the model's own or a 0x14-byte copy at `+0x13C` + 0x14 k), `+0x1DC` the clock, `+0x1E0` the model's length (entry `+0x14`), `+0x1E4` the step (1 / the game manager's rate, 1/60), `+0x1E8` the matrices (0x40 per model object), `+0x1EC` the animators (0xD0 each), `+0x1F0` the model entry.

- `crowd3d_new` (`0x343530`): every slot's model and pairs to −1 and cleared (`crowd_slot_clear` `0x343DA8`: counts, clock and pointers 0, ids −1, frames 0), the manager kept at `[gp+0xF18]`; destructor `crowd3d_destroy` (`0x3435F0`: each slot's animators and matrices freed, `[gp+0xF18]` cleared); `crowd3d_clear` (`0x343688`) frees and clears every slot; `crowd3d_unload_location` (`0x3436D0`) passes a location to each slot (`crowd_slot_unload_location` `0x344360`: every member whose id's low byte is that location leaves, as below).
- **Add** (`crowd3d_add` `0x343728`, native 80): the slot holding the instance's model, else the first free one, which takes the model; the first free pair (none: nothing); the first member builds the slot (`crowd_slot_start` `0x343E30` → `crowd_slot_build` `0x343E70`); the instance's own drawing is turned off (2 off, 4 on), its id kept, its frame `rand_clock()` modulo the frames (0 with none), the count raised. **Remove** (`crowd3d_remove` `0x343A00`): the pair cleared, the instance drawn again (4 off, 2 on), and at count 0 the slot freed (`crowd_slot_release` `0x3442C8`, also `crowd_slot_free` `0x343E10`) and cleared.
- **The build** (`crowd_slot_build`): the matrices allocated, one animator per model object with a track (vtable `0x490460`, then `0x490440`; `0x350E98`, `0x360D88`, set up from its object by `0x350E60`), each sampled at the clock (vtable `+0x14`), the matrices made (`crowd_slot_matrices` `0x344568`), and the material table: an animated material (its `+0x10` set) gets a copy record with the original's `+0x0C` and its first frame (the animation's `+0x04`). The loop writes the three 0xFFFF shorts at `+0x13E` of the **first** record each time, not the k-th (the disassembly agrees: the pointer is the table's base + 2).
- **Tick** (`crowd3d_tick` `0x343B90` → `crowd_slot_tick` `0x3444B8` per used slot): the clock gains the step and wraps by the length; each animator sampled at it; the matrices made again. **The matrices**: per model object, from its animator's matrix (`+0x90`) or its rest matrix (object record `+0x0C`), times its parent's for a child; the translation × the instance's scale (`+0x84`).
- **Draw** (`crowd3d_draw` `0x343C00` → `crowd_slot_draw` `0x3448E0`): each member whose location is shown (as the Conveyor's draw) is drawn with the slot's matrices: through the renderer's `+0x304` when there are fewer than 2 frames, else with its frame set into the material table (`crowd_slot_set_frame` `0x3441F8`: each animated material's first short = the animation's frame k) through `+0x2FC` with the table and the instance's `+0x10`.
- Save (`crowd3d_save` `0x343C70`: per slot the model id, then a used slot's first 0x10C bytes, `crowd_slot_save` `0x344A88`) and load (`crowd3d_load` `0x343D08`: cleared first, then the same, a used slot rebuilt, `crowd_slot_load` `0x344AC0`).

## Spline references and the intrusive list

A **spline reference** (0x10 bytes; the Spline and MultiSpline modifiers' `+0x48`): `+0x00` the spline's id (the location in the low byte, its index in the location's spline list `+0x44` above), `+0x04` a segment index, `+0x08` that segment (walked from the spline's first, `+0x24`, along each segment's `+0x64`), `+0x0C` the spline's length (`0x344FB0`). Save (`splineref_save` `0x345000`) writes the id and index; load (`splineref_load` `0x345038`) reads them and finds the segment and length again.

- `spline_in_view` (`0x344DE8`; no caller found, by call or pointer): the renderer's view test of the spline's box (its entry `+0x04`–`+0x18`); true unless outside.
- `spline_draw` (`0x344EF8`, from `multispline_draw_copies` when the MultiSpline's `+0x1C` is set: native 20's parameter 10, 1 unless the script passes 0, as locations 5's and 15's do; read 2026-10-13, an earlier reading took it for a debug switch): the line state (`[gp+0xE84]`: `+0x10` 0xFFFF, flags bits 2–6 to 1) and every segment of the spline (the segment's spline `+0x68`: its count `+0x20`, first `+0x24`) that passes `splineseg_in_view` (`0x345100`: its box `+0x6C`–`+0x80`) drawn through the renderer's `+0x25C` (`gfx_draw_cubic`) with the colour given (`+0x20`, parameters 6–9, taken as A, R, G, B × 128: opaque black by default) and 10 points: **the cable cars' cables** (location 8's two `GondolaRail` splines, and the lines of the other cable cars and gondolas). Ported: `ssx3-game`'s `draw_cables`.
- The modifiers' lists are doubly linked through a two-word link (next, prev): `link_push_front` (`0x3451C8`), `link_push_back` (`0x3451E8`: walks to the last and appends), `link_remove` (`0x345228`: unlinks and clears both words).

## The particle modifiers' bases and loads

The **particle modifier base** (vtable `0x490C68`; counted in `[gp+0xF1C]`): `+0x00`/`+0x04` its link in the ModifierBlock's list, `+0x08` the vtable, `+0x0C` its object. `pmod_base_new` (`0x345260`), `pmod_base_load` (`0x345290`: the object by reference), `pmod_base_destroy` (`0x3452F0`: uncounted, unlinked, freed with bit 0), `pmod_base_save` (`0x345358`: the object). Its vtable: `+0x0C` destroy, `+0x14` kind (base and Particle 1, DynamicParticle 2, Halo 3), `+0x1C` stop (a stub but in the DynamicParticle's), `+0x24` save, `+0x2C` update, `+0x34` draw, `+0x3C` a stub.

- **ParticleModifier** (vtable `0x490C20`, counted `[gp+0xF20]`): load (`particlemod_load` `0x345470`: the base, its emitter at `+0x50` constructed (`0x36FB58`), its done flag `+0x1E4`; while not done, its 0xD8-byte record (`+0x1E0`), its matrix (`+0x10`), `emitter_new` and the emitter's own state (`0x370638`); once done the identity and no record), destructor (`particlemod_destroy` `0x345598`: the record freed, the emitter's destructor `0x370298`, the base's), save (`particlemod_save` `0x3456B8`: the same order, `0x3705E8` for the emitter).
- **DynamicParticleModifier** (vtable `0x490BD8`, counted `[gp+0xF24]`; its emitter at `+0x60` with vtable `0x490CE0` at `+0x258`): load (`dynparticlemod_load` `0x345848`: 0x50 bytes at `+0x10` (`+0x18` done, `+0x30` its place, `+0x40` its velocity); while not done its record (`+0x260`), `dynemitter_setup` with −1, the emitter's state (`0x370E58`) and one `dynemitter_tick` of 0.016666668 s (gp−0x2B54) at the place and velocity), destructor (`dynparticlemod_destroy` `0x345950`), save (`dynparticlemod_save` `0x345B68`), stop (`dynparticlemod_stop` `0x345B28`, not a function in Ghidra: `+0x14` = 1, so it stops emitting and empties, `dynparticlemod_update`).
- **HaloModifier** (vtable `0x490B90`, counted `[gp+0xF28]`): load (`halo_load` `0x345C88`: 0x30 bytes at `+0x10`), destructor (`halo_destroy` `0x345CF0`), save (`halo_save` `0x345DC8`).

## FlexBridge (type 5, vtable `0x48FBE0`; unused)

A rope bridge: the instance's quad replaced by a strip of 2n vertices hung on a chain of n spring nodes. Native 11 (`0x2FCAF0`; defaults `0x4FAFC0`, ten words: 0 a spring 500, 1 a damping 1, 2 a torsion 2400, 3 its damping 0.1 (gp−0x3398), 4 a push gain 0.1, 5 a twist gain 10 (× 0.000001, gp−0x2A90), 6 a rest-length ratio 0, 7 the nodes 16, 8 the instance) makes one (0xB0 bytes) where `object_make_check` with 5 allows.

**The nodes** (`SpringNodes`, the bridge's `+0x50`): `+0x00` n, `+0x04` the spring k, `+0x08` the damping c, `+0x0C` the torsion t, `+0x10` its damping, `+0x14` the push gain (the bridge's `+0x64`), `+0x18` the twist gain (`+0x68`), `+0x1C` the ratio, `+0x20` the spacing (the quad's long side / (n − 1)), `+0x24` the nodes (0x50 each: `+0x00` place, `+0x10` velocity, `+0x20` twist angle, `+0x24` its rate, `+0x30` force, `+0x40` torque). `springnodes_init` (`0x353870`: no array), `springnodes_destroy` (`0x353880`), `springnodes_setup` (`0x3538D0`: the header from the record, then `springnodes_alloc` `0x3539C8`: n zeroed nodes), load (`springnodes_load` `0x353948`: the 0x24-byte header, the array made and read) and save (`springnodes_save` `0x3540A0`).

**The step** (`springnodes_step` `0x353A88`, dt = 1 / the game manager's rate): the end nodes never move. For each inner node i, with d₋ = p(i−1) − p(i), d₊ = p(i+1) − p(i) and L = ratio × spacing: F = k (d₋ (1 − L/|d₋|) + d₊ (1 − L/|d₊|)) + dt k (v(i−1) + v(i+1) − 2 v(i)) − c v(i) + (0, 0, −980); τ = t (θ(i−1) + θ(i+1) − 2θ(i)) + dt t (ω(i−1) + ω(i+1) − 2ω(i)) − t_damp ω(i); each plus the node's gathered force and torque. Then, semi-implicitly with D = 1 + 2 dt² k: v += (dt F(i) + dt³ k (F(i−1) + F(i+1)) / D) / D (the ends' F zero), p += dt v; the twist the same with t (D = 1 + 2 dt² t), θ += dt ω. Every node's force and torque cleared.

- **`flexbridge_new`** (`0x345E18`): the object base (type 5), the nodes set up with the quad's long side (the renderer's corners for the instance, `+0x30C`), `+0x40` 100, `+0x44` 12; the mesh built (`flexbridge_build` `0x346168`), the nodes placed (`flexbridge_place_nodes` `0x346800`), the mesh updated (`flexbridge_update_mesh` `0x3470A0`); the instance's drawing to the object (2 off, 4 on) and its collision to the object's bounds (0x20 off, 0x40 on).
- **The build**: a dynamic mesh from the renderer (`+0x264`, n by 2, at `+0x78`), vertices (`+0x7C`, 2n), normals (`+0x80`, 2n) and faces (`+0x84`, 6 bytes a segment: (i, n + i, i + 1), (n + i, n + i + 1, i + 1)); two rows of n vertices, UVs and colours spaced evenly along the quad's two long edges, handed to the mesh (`+0x34`); the bounds the instance's box ± 100 cm, moved in the collision grid.
- **Place the nodes**: node i at the middle of vertices i and n + i; `+0x30` vertex 0 − node 0 and `+0x20` vertex n − node 0 (the half-widths to each side).
- **Update the mesh** (also each tick): vertex i = node + `+0x30` cos θ + Z |`+0x30`| sin θ, vertex n + i = node + `+0x20` cos θ − Z |`+0x20`| sin θ (Z `0x4FEB60`, `math_sincos`); two normals a segment from the cross products of its edges, normalised; the bounds the box of the vertices under the object's matrix (from ±1e10, gp−0x2B44/−0x2B40), moved in the grid; the positions handed to the mesh (`+0x1C`).
- **Tick** (`+0x14`, `flexbridge_tick` `0x347070`): the step, then the mesh update. **Draw** (`+0x24`, `flexbridge_draw` `0x347648`): shown as the Conveyor's; unless outside the view, a render state pushed (`[gp+0xE84]` + 0x14, its mode 5), the mesh drawn with the object's matrix and the instance's materials (`+0x94`), or the instance itself without a mesh, the state popped.
- **The instance query** (`+0x13C`, `flexbridge_query` `0x346D30`; `+0x134` takes it over): only for a query with mode bit 1; the query moved into the object's frame (its `+0x0C` with 1 / the instance's scale), `mesh_query` against the strip (a header of 2(n − 1) faces and 2n vertices), the query restored (`+0x14`); each hit cleared, then its point × the scale and its normal turned back into the world, `+0x44` 1, `+0x48` 0, `+0x50` the instance, `+0x5C` the model's last object, `+0x4C` that object's surface (`+0x88` entry, short `+0x1A`); its `+0x60` stays −1 from the clearing.
- **A rail's motion** (`+0x154`, `flexbridge_rail_motion` `0x346B98`) and **weight** (`+0x15C`, `flexbridge_rail_weight` `0x346900`), for a hit whose `+0x60` (a vertex k) is ≥ 0, node k / 2: the motion adds the node's velocity and, about its place, the turn ω = M (X × the twist rate) (X `0x4FEB40`); the weight adds to the node's force M⁻¹ (force − M's translation × force.w) × the push gain, and to its torque the twist gain × (the vertex's normal in the world · force) × (r · the across direction). Since the query leaves `+0x60` at −1, neither acts on the bridge's own hits.
- Destructor (`flexbridge_destroy` `0x346030`: the arrays and the mesh freed (`+0x26C`), the grid entry back to the instance's own box, the nodes' destructor with 2, `object_base_destroy`), load (`flexbridge_load` `0x345FA8`: the nodes, the mesh built, 0x30 bytes at `+0x20`, the mesh updated), save (`flexbridge_save` `0x347800`).

## The flex rails: base, FloatRail, SpringRail (unused)

Rails strung through up to eight instances (or model objects of them) that give when ridden. Neither native (49, 70) is called by a world script.

**The base** (vtable `0x48FA40`): `flexrail_new` (`0x347858`: the object base with the subclass's type; `+0x20` the node count, the record's words 1–8 not −1; `+0x24` a rail mask, word 17; `+0x50` (n − 1) cubic segments of 0x40 bytes; `+0x58` a `Tube` (`0x372060` with 8n − 9)), `flexrail_load` (`0x347970`: the 0x30 bytes from `+0x20` and the same arrays), `flexrail_destroy` (`0x347A58`: the segments freed, the tube destroyed with 3, `object_base_destroy`), `flexrail_save` (`0x348608`). Its tick (`flexrail_tick` `0x347AD0`): `+0x17C` (the nodes' physics), `+0x184` (the segments again), then `flexrail_move_bounds` (`0x347B20`: `+0x194` the bounds `+0x30`/`+0x40`, and the rail's grid entry moved, octree kind 2). Its draw (`flexrail_draw` `0x347B90`): the view test of the bounds, a table of debug colours set once (`0x4FF0C0`–`0x4FF13C`, `[gp+0x2910]`), the line state, and an empty loop over the segments: it draws nothing. `flexrail_grid_insert` (`0x348658`: a 0x10-byte entry, kind 3, the rail, into the octant its key picks) and `flexrail_grid_remove` (`0x348710`: out of the grid, the octant node freed when all its eleven words are empty).

**The nearest point** (`flexrail_nearest` `0x347D58`, the rail queries' path for flex rails; arguments: the rail, the point, a mask, a found flag, the best distance, the hit): nothing unless the mask meets `+0x24` and there are two nodes. For each segment j with P(t) = C_j (t³, t², t, 1): the four chords between t = 0, 0.25, 0.5, 0.75, 1, the point projected on each (clamped to the chord), the closest of those and t = 0 picked (index c); then a golden-section search (0.381966, 0.618034; gp−0x2B18, −0x2B14) on [low c, high c] (the tables at `0x48E148`: 0, 0, 0, 0.25, 0.25 and `0x48E160`: 0.75, 0.75, 1, 1, 1), at most 24 steps, until the bracket is within 0.0005 (gp−0x2B10). When none was found yet or it is nearer than the best: the hit, kind 2, at P(t), its direction the normalised C_j (3t², 2t, 1, 0), `+0x50` the instance, `+0x5C` the model object of segment j (`+0x18C`, below; at least 0 for the surface), `+0x64` j, `+0x68` t, `+0x4C` that object's surface (−1 → 0).

**FloatRail** (type 20, vtable `0x48F8A0`; native 49, `0x2FF0B8`; defaults `0x4FB438`: 0 the instance, 1–8 the node instances (−1), 9–16 their model objects (−1), 17 the mask 1, 18 a spring 0.5, 19 a damping 0.5, 20 a push gain 1; 0x80 bytes where `object_make_check` with 0x14 allows). `floatrail_new` (`0x348860`): `+0x60`–`+0x68` spring, damping, gain; nodes of 0x50 (`+0x70`: `+0x00` force, `+0x10` velocity, `+0x20` place, `+0x30` rest, `+0x40` instance, `+0x44` model object) for the given instances, packed, each placed at its object's translation (`floatrail_node_place` `0x348CE8`, `instance_object_matrix`; place and rest); then the segments (`floatrail_segments` `0x348D70`), the bounds (`floatrail_bounds` `0x348BD8`: the nodes' box ± 200 cm) and into the grid.
- **The segments**: a Catmull-Rom spline through the places, per axis the basis at `0x4FF4C0` (written by the modifiers' static initialiser `0x35F8D8`: entries −0.5, 1.5, −1.5, −2.5, 2 among them) times the four places (the first segment repeats node 0, the last its end node), stored transposed.
- **The physics** (`+0x17C`, `floatrail_update` `0x3493B0`): each node whose instance has an object takes its place and rest from it again; then a = −spring (place − rest) + gain × force − damping × velocity; the place gains velocity × tick, then the velocity a × tick; the force cleared.
- **A rail's weight** (`+0x15C`, `floatrail_rail_weight` `0x349260`, not a function in Ghidra): for the hit's segment j (`+0x64` ≥ 0) and t (`+0x68`), node j's force gains the force × (1 − t), node j + 1's × t. **Motion** (`+0x154`, `floatrail_rail_motion` `0x349308`, not a function in Ghidra): the hit's velocity gains node j's velocity × t and node j + 1's × (1 − t), the weights the other way round from the force's (the disassembly agrees).
- Load (`floatrail_load` `0x348A68`: the three words, the nodes, segments, bounds, grid), destructor (`floatrail_destroy` `0x348B78`: out of the grid, nodes freed, the base's), save (`floatrail_save` `0x349598`). Its `+0x18C` (`0x361070`) and `+0x194` the bounds.

**SpringRail** (type 21, vtable `0x48F700`; native 70, `0x2FF310`, not read here; the constructor takes the record's words as FloatRail's does; 0x60-byte nodes: `+0x00` place, `+0x10` the rest offset to the next node, `+0x20` a bend (an angle vector), `+0x30` its rate, `+0x40` a torque, `+0x50` instance, `+0x54` model object). `springrail_new` (`0x349610`): nodes placed (`springrail_node_place` `0x349AF0`), each rest offset p(i+1) − p(i), the segments (`springrail_segments` `0x349B78`, as FloatRail's with 0x60-byte nodes), the bounds (`springrail_bounds` `0x3499E0`, ± 200 cm), into the grid.
- **The physics** (`+0x17C`, `springrail_update` `0x34A390`): per segment τ = −spring × bend − damping × rate + torque; the bend gains rate × tick, the rate τ × tick; then down the chain, with the bends summed so far B, node i + 1 = node i + |rest i| × the normalised (rest i + rest i × B); the torques cleared. The first node never moves.
- **A rail's weight** (`+0x15C`, `springrail_rail_weight` `0x34A030`, not a function in Ghidra): the force capped at 200 long; T = force × R, R = the hit's point − node 0; every segment k before the hit's j gains the gain × T × |rest k| / |R| in its torque, and segment j the gain × T × |hit − node j| / |R|. **Motion** (`+0x154`, `springrail_rail_motion` `0x34A300`, not a function in Ghidra): for k = 0 … j the hit's velocity gains (hit − node k) × rate k; its turn is left alone.
- Load (`springrail_load` `0x349878`: no bounds pass; they come back with the base's bytes), destructor (`springrail_destroy` `0x349980`), save (`springrail_save` `0x34A6D8`).

## Flags and the flag manager

**Flag** (type 10, vtable `0x48F580`): its draw (`+0x24`, `flag_draw` `0x34A9E0`) is `jr ra`: the flag manager draws the flags by group. Load (`flag_load` `0x34A930`: the object base only; the flag's group comes back with the manager's load), save (`flag_save` `0x34A9C0`: `object_save` only), destructor (`flag_destroy` `0x34A968`: the instance taken out of its group, `flagman_remove`, then `object_base_destroy`).

**A flag group** (0x188 bytes, vtable `0x48F568` at `+0x184`; 15 in the manager from `+0x20`): `+0x00`–`+0x57` the parameters the flags share (`flag_params_init` `0x34A9E8`: `+0x58` −1 and `+0x5C` 0), `+0x58` the model's id, `+0x5C` the member count, `+0x60` the dynamic mesh, `+0x74` the grid's vertices, `+0x88`/`+0x8C` the texture scroll, `+0x90` the parity, `+0x94` the members (instances).
- `flag_group_init` (`0x34AA00`): the parameters cleared, no mesh or vertices, the members cleared, and the parity taken from `[gp+0xF38]`, which alternates 0, 1 from one group to the next (so half the groups rebuild their grid on each frame). Destructor `flag_group_destroy` (`0x34AA80`).
- `flag_group_matches` (`0x34AAB0`): a group in use whose model is the instance's (its entry's first word) and whose 0x58 parameter bytes equal the new flag's (`memcmp` `0x415BB8`).
- `flag_group_remove` (`0x34AC30`): in a group of the instance's model, the member with the instance's id (`+0x78`) is replaced by the last; at count 0 the group is freed (`flag_group_free` `0x34B280`: the mesh released, renderer `+0x26C`, and the vertices freed). 1 when removed.
- **Draw** (`flag_group_draw` `0x34B478`): only while the debug menu's flag switch (`[gp+0x116C]`, `dbgmenu_flags`, 1 at start) is on. A render state pushed from the one at `0x500E20`; with the group's byte `+0x03` set, its alpha field (bits 12–19) 0xFF and mode 11, else mode 5. Each member whose location is shown and whose box (`+0x60`–`+0x74`) passes the view test is drawn with the group's mesh at its own matrix (`+0x10`) and materials (`+0x94`), under a texture matrix whose translation is the scroll; without a mesh, the instance itself (`+0x304`). The state popped. The grid's draw (`0x385730` → `gridmesh_draw`) takes from the member's materials only the texture (the i16 its second word points at) and sets only the state's kind (3) and texture, so the flags draw under the default state ([render.md](render.md), *The default state*: the opaque bucket, ATST GREATER 0, Z writes on, ZTST GEQUAL, layer 4, no clamp) with that blend, unlit, with no second pass; none of the material's own flags count (read 2026-10-12; ported, `ssx3-game`'s `render/gs.rs`, `ModelMaterial::flag_grid`).
- Save (`flag_group_save` `0x34BDA8`: the first 0x60 bytes, then each member by reference) and load (`flag_group_load` `0x34BE40`: the same, then a group with members built again from the first, `flag_group_new` `0x34AB00`).

**`cFlagManager`**: destructor (`flagman_destroy` `0x34BF80`: the 15 groups' destructors, last to first, then `managed_object_delete`), `flagman_remove` (`0x34C0C8`: the first group in use that holds the instance lets it go), draw (`+0x24`, `flagman_draw` `0x34C2C0`: each group in use), save (`+0x64`, `flagman_save` `0x34C310`: all 15 groups, used or not) and load (`flagman_load` `0x34C360`). The manager's wind and its random walk (`+0x10`–`+0x18`) are not saved.

## Fence (type 9, vtable `0x48F370`; unused)

A fence panel that wobbles when touched: the instance's quad redrawn as an 8 × 2 strip whose columns bulge by a half sine. Native 10 (`0x2FC948`; defaults `0x4FAFB0`: 0 the instance, 1 a word 0, 2 a scale 0.5) makes nothing itself: it only calls `object_make_check` with 9 and the record on an instance that already has an object. `fence_new_hit` (`0x34C3B0`) has no caller, by call or pointer; the reachable maker is `fence_new` (`0x34C580`), from `fence_pass_on`.

Fields: `+0x1C`–`+0x2B` the record (`+0x1C` then set to −1; `+0x20` both rows move when 1; `+0x24` the scale), `+0x2C` the bend, `+0x30` the amplitude, `+0x34` the rate, `+0x38`/`+0x3C` countdowns to pass the wobble on forward and back, `+0x40` the dynamic mesh, `+0x44` and `+0xA4` the two rows' rest vertices (8 × 12 bytes each), `+0x104`/`+0x108` the neighbours forward and back.

- **`fence_build`** (`0x34CCB0`): the neighbours cleared (so both stay 0 and nothing is ever passed on), the instance's drawing to the object (2 off, 4 on), a dynamic mesh of 8 by 2 (renderer `+0x264`), the two rows, UVs and colours spaced in sevenths (gp−0x2AC4, 0.14285715) along the quad's two edges (renderer `+0x30C`), handed to the mesh (`+0x34`), then bent once.
- **`fence_bend`** (`0x34CA60`): with a mesh, the offset (200, 0, 0) × bend × scale times the table at `0x44ABD0` (0, 0.38267, 0.7071, 0.92387, 0.92387, 0.7071, 0.38267, 0) for column k; row 0 always moves by it, row 1 too when `+0x20` is 1 (else it stays at rest); the positions to the mesh (`+0x1C`).
- **`fence_kick`** (`0x34D1B8`, a strength s): the amplitude gains |s|, at most 1; the rate becomes the amplitude × −0.1 or × 0.1 (gp−0x2ABC, −0x2AB8, −0x2AB4): negative when moving backward, or at rest with s < 0.
- **Touch** (`+0x144`, `fence_touch` `0x34D118`): below amplitude 1, a kick of (touch `+0x20` · touch `+0x10`) × 0.001 (gp−0x2AC0) × touch `+0x30`, and both countdowns armed at 4 if idle. `fence_new_hit` makes the same from a hit, the strength from the hit's direction, or with a mesh the instance's x axis, against the hit's `+0x10`, × 0.001 × |hit `+0x30`|.
- **Tick** (`+0x14`, `fence_tick` `0x34C910`): each countdown that reaches 0 passes the wobble on (`fence_pass_on` `0x34C748`: with a mesh and a neighbour, s = amplitude × 0.4 or × −0.4 (0x49FF98, 0x49FF9C) by the rate's sign; a neighbour without an object gets a new Fence (0x10C bytes, `fence_new`: the record copied, built, kicked with s, both countdowns 4) when |s| ≥ 0.25; one holding a Fence is kicked and its countdown armed, `fence_kick_arm` `0x34C8B0`); the bend gains the rate; once the amplitude and |bend| are both under 0.01 (gp−0x2AD0) the object ends (`+0x114` with 1); at ± the amplitude the bend stops there, the amplitude halves and the rate turns round at the new amplitude × 0.1 (gp−0x2ACC, −0x2AC8); then `fence_bend`.
- **Draw** (`+0x24`, `fence_draw` `0x34D240`): as the FlexBridge's (location, view test of the instance's box, a pushed render state in mode 5, the mesh at the instance's matrix with its materials, or the instance itself).
- Destructor (`fence_destroy` `0x34C648`: the mesh released, `object_base_destroy`), load (`fence_load` `0x34C6B0`: 0x24 bytes from `+0x1C`, built again), save (`fence_save` `0x34D428`).

## The animated base's matrices

The animated base's vtable (`0x490638`, on the wrapper's `0x490998`) takes over `+0x0C` (destroy), `+0x64` (save), `+0x7C`, `+0xD4`, `+0xDC`, `+0xEC`, `+0xF4`, `+0x104` (`0x34E6A8`) and `+0x10C`.

- **`anim_object_matrices`** (`+0x10C`, `0x34D7E0`; arguments: A, the parent matrix, the output array): per model object k in order (the model's object records, 0x10 each: `+0x00` the parent, `+0x08` a track, `+0x0C` the rest matrix), the local matrix is the next animator's (`anim_animator_matrix`, counting only objects with a track) or the rest matrix; its translation × the instance's scale (`+0x84`, w kept); the result is the parent's result (or the given matrix for a root, parent −1) × the local. The same as `object_rest_matrices` but for the animators.
- **`anim_animator_matrix`** (`0x34DDE8`): animator j's matrix (`+0x90` of its 0xD0 bytes, A`+0x48`), or the identity (`0x4FEBA0`) when there are no animators.

## Floating (type 14, vtable `0x48F1C8`; unused)

Something bobbing on water: the instance's root objects ride a damped spring in height and two damped tilts, pushed by what lands on it. Native 14 (`0x2FB7D8`; defaults `0x4FAE78`: 0 the instance, 1 a height spring 10, 2 its damping 10, 3 a tilt spring 40, 4 its damping 10, 5 a push gain 0.2 (gp−0x339C), 6 a tilt gain 10 (× 0.000001, gp−0x2AA4)) makes one (0x7C bytes, a wrapper) where `object_make_check` with 0xE allows.

Fields (`floating_new` `0x34E720`): `+0x2C` the height spring, `+0x30` its damping, `+0x34` the push gain, `+0x38` the tilt spring, `+0x3C` its damping, `+0x40` the tilt gain, `+0x44` the gathered push, `+0x48` the height's rate, `+0x4C` the rest height and `+0x50` the height (both the instance's z, `+0x48`), `+0x54` tilt a, `+0x5C` its rate, `+0x60` its torque, `+0x64` tilt b, `+0x6C` its rate, `+0x70` its torque, `+0x74` the matrices (0x40 per model object), `+0x78` a moving box (0x30 bytes: the box, then the half-size, made by `floating_make_box` `0x34E980` with `object_bounds_half_size`). The object is flagged moved and the instance's drawing goes to it (2 off, 4 on).

- **Tick** (`+0x7C`, `floating_tick` `0x34F3F8`, not a function in Ghidra; dt = 1 / the game manager's rate): the height's acceleration −spring (h − rest) + gain × push − damping × rate; each tilt's −tilt spring × tilt + tilt gain × torque − tilt damping × rate; the height and tilts gain their old rates × dt, then the rates the accelerations × dt; each tilt kept within ±1.3962635 (80°; gp−0x2AA0, −0x2A9C; `min.s` after the compare); flagged moved; push and torques cleared.
- **The matrices** (`+0x10C`, `floating_matrices` `0x34EBE8`): a root object's local matrix is its rest matrix (translation × the instance's scale) under the turn from tilt a and tilt b (and 0) and the lift (0, 0, h − the parent matrix's z), all under the parent matrix; a child is its rest matrix under its parent's result. The moved flag cleared.
- **A rail's weight** (`+0x15C`, `floating_rail_weight` `0x34F0C8`): with r = the hit's point − the object's place and X, Y its matrix's axes (`0x4FEB40`, `0x4FEB50`): the push gains force · the hit's `+0x10`, torque a (force × r) · X, torque b (force × r) · Y. **Motion** (`+0x154`, `floating_rail_motion` `0x34F258`): the wrapper's first, then ω = X × rate a + Y × rate b; the hit's velocity gains (0, 0, the height's rate) + r × ω and its turn ω.
- **Moving bounds** (`+0x194`, `floating_moving_bounds` `0x34EA08`): with a box, the object's place ± the half-size, kept and moved in the grid; else the wrapper's. `+0x18C` (`floating_restore_box` `0x34EB10`): with a box, the grid entry back to the instance's own box and the box freed (`floating_free_box` `0x34E9D0`); else the wrapper's (`0x3562A8`).
- Load (`floating_load` `0x34E850`: the wrapper's, a word saying whether there was a box (one made again), the 0x48 bytes from `+0x2C`, the matrices, flagged moved), destructor (`floating_destroy` `0x34E930`: the box out, the matrices freed, the wrapper's), save (`floating_save` `0x34F550`).

## DeadFade (type 22, vtable `0x4912F0`; unused by the scripts)

An instance fading out, its texture scrolling, before it becomes a DeadNode by a mode. Made by native 71 (`0x2FC300`; defaults `0x4FAF10`: 0 the instance, 1 the DeadNode mode 0, 2 the fade's time 2 s, 3 a scroll rate 25 a second; 0x3C bytes), which no world script calls, and by `object_make_check` (`0x2FAD3C`) when a DeadFade replaces an object (that object passed in).

- **`deadfade_new`** (`0x350218`): `+0x1C` the instance, `+0x20` the mode, `+0x24` the time (the record's first three words), `+0x28` the alpha 1, `+0x2C` its step (tick / time), `+0x30` the scroll 0, `+0x34` its step (rate × tick), `+0x38` the matrices: the replaced object's posed matrices when it has them (its `+0xD4`, then `+0xDC`), else every model object's rest matrix (translation × the instance's scale) under its parent, the root under the replaced object's matrix (`+0xC4`) or the instance's (`+0x10`). The replaced object is destroyed (`+0x0C` with 3); the instance's collision (0x20, 0x40) and own drawing (2) go, 4 on.
- **Tick** (`+0x14`, `deadfade_tick` `0x350700`): the scroll gains its step; while the alpha is above 0 it loses its step, else `deadnode_by_mode` (`0x2D19E8`) with the instance and the record (mode in its second word). Its wrapped end (`+0x11C`, `deadfade_end` `0x350758`) does the same at once.
- **Draw** (`+0x24`, `deadfade_draw` `0x350780`): the location and view tests as the Conveyor's; then the renderer's `+0x2FC` with the alpha, the instance, its materials (`+0x94`), the matrices, and a texture matrix: the identity with its last row (0, 0, −scroll, 1).
- Load (`deadfade_load` `0x350660`: the object base; no matrices, `+0x38` 0), destructor (`deadfade_destroy` `0x3506A8`), save (`deadfade_save` `0x350938`: `object_save` only, so a loaded DeadFade has no record, alpha or matrices).

## Hide and RestoreNode loads, the slides' helper

`hide_load` (`0x3509D0`) and `restorenode_load` (`0x350AA0`): the object base and the class's vtable (`0x491170`, `0x490FF0`); `hide_save` (`0x350A08`) and `restorenode_save` (`0x350AD8`): `object_save`. `model_has_track` (`0x350160`, from `slide_precompute`): 1 if any of the instance's model objects has a track (record `+0x08`).

## `InstancesMan`

`+0x00` the location (a byte), `+0x08` the free list (through each free instance's first word), `+0x0C` the array of 0xB0-byte instances. `instman_destroy` (`0x350BE8`: the array freed, then itself with bit 0). `instman_take` (`0x350C38`): the first free instance (none is checked for: an empty list writes through a null pointer), its id (`+0x78`) the location | its index << 8 (the index by the multiply by −0x45D1745D, a division by 0xB0), flag 0x2000. `instman_claim` (`0x350C98`): the free instance with a given id's index unlinked and stamped the same way, or null. `instman_free` (`0x350D28`): onto the free list. `instman_copy` (`0x350D38`): another instance's 0xA0 bytes copied over one, its id kept, 0x2000 set. `instman_by_id` (`0x350D88`): for an id of this location, the instance at its index, stamped again; else 0.

## Animator helpers

An animator (0xD0 bytes): `+0x00` 0x40 bytes of state (the channels' segment cursors), `+0x40` its track, `+0x44`–`+0x58` the track's six rest values, `+0x84` its vtable (`+0x0C` destroy, `+0x14` sample at a time), `+0x90` its matrix. Kinds: `0x490460` (the base, `anim_track_sample` `0x351000`), `0x490440` (the matrix kind, `0x3512C8`), `0x490420` (`0x351528`, a call of `0x351000`).

- `animator_init` (`0x350E98`): both 0x40-byte blocks and the track cleared. `animator_set_track` (`0x350E60`): the track and its six rest values. `animator_new` (`0x350DF8`: base vtable, cleared, the track, sampled at the time given) and the two kinds' makers `animator_matrix_new` (`0x350F48`: identity matrix, the track at `+0x40`, `0x3512C8`) and `animator_plain_new` (`0x3514D8`); neither maker has a caller (the animated base and the crowd build their animators in place).
- `animator_save` (`0x350ED8`) and `animator_load` (`0x350F10`): the first 0x40 bytes. Neither has a caller.
- `animator_premultiply` (`0x351410`, from AnimDelta's `0x358C08`): the animator's matrix becomes the given matrix × it.
- `channel_segment` (`0x351548`; the time in `$f12`, the channel {count, segments}, a cursor): the segment after the cursor when the time lies in its [`+0x10`, `+0x14`); else from the first, the first whose end is past the time (the last at most); the cursor follows.

## MeshAnim's other methods

The vtable (`0x48F048`): `+0x0C` `meshanim_destroy` (`0x351CD0`: `object_base_destroy`), `+0x14` the tick, `+0x24` the draw, `+0x64` the save, `+0x114` `meshanim_end`, `+0x11C` `meshanim_wrapped_end`.

- **Draw** (`meshanim_draw` `0x3522D8`): only while the time (`+0x1C`) is above 0, and only once every one of the model's materials has its texture loaded (each material's index within the world's texture table, `[gp+0x16E0]`'s `+0x04`: `+0x50` the count, `+0x4C` the entries, the entry's upper 24 bits not 0); else nothing is drawn that frame. Each piece k's matrix is made from its quaternion (`+0x30` + 0x10 k) as a rotation, its place (`+0x3B0` + 0x10 k) the translation; the alpha is 1, or the time left when parameter 12 (`+0x24`) is at least 0 and the time has fallen to it or below: **parameter 12 is a fade-out time** (−1 by default: none). Drawn through the renderer's `+0x2FC` with the alpha, the instance, its materials, the identity and those matrices, flags 0x420.
- **Wrapped end** (`meshanim_wrapped_end` `0x352248`): with parameter 1 (`+0x6B0`) 0, `object_die` (destroyed, a DeadNode in its place); otherwise the instance's flags back to its entry's (keeping 0x300), drawing on, and the object destroyed. (`meshanim_end`, read before, also goes by it: 0 a DeadNode, 2 destroyed, else it stays.) So the parameter list in [scripts.md](scripts.md) (*MeshAnim*: "1 (0; kept at `+0x6B0`, not read)") is wrong about "not read"; the same paragraph's end describes its effect.
- Load (`meshanim_load` `0x351C30`: the object base, 0xC bytes at `+0x1C`, then the time set to −1, so a loaded MeshAnim is over and draws nothing) and save (`meshanim_save` `0x352520`: the same 0xC bytes).

## The ModifierBlock's other functions

Layout (0x28 bytes): `+0x00` the motion modifier, `+0x04` the UV scroll, `+0x08` the TexFlip, `+0x0C` the BoostModifier, `+0x10`/`+0x14` the particle modifiers' list (a two-word link; the list's vtable `0x490CB0` at `+0x18`), `+0x1C` the RailModifiers' list (its vtable `0x490B70` at `+0x24`). The particle modifiers' vtable: `+0x14` the kind (1 Particle, 2 DynamicParticle, 3 Halo), `+0x1C` stop, `+0x24` save, `+0x2C` update, `+0x34` draw, `+0x3C` set property.

- `modblock_new` (`0x352570`: all empty) and `modblock_destroy` (`0x3525B0`: each slot freed (`modblock_free_motion` `0x352B98`, the modifier's `+0x0C` with 3; `modblock_free_uvscroll` `0x352BE0` and `modblock_free_texflip` `0x352C18`, `mem_free`; `modblock_free_boost` `0x352C50`, its `+0x0C` with 3), every particle modifier destroyed (`modblock_free_particles` `0x352C98`), every RailModifier removed (`modblock_remove_rails` `0x352DC8` with −1), the rail list's destructor (`0x35B198`), the particle list unlinked; freed with bit 0).
- The motion modifier's questions, each 0 / nothing without one: `modblock_bounds` (`0x352650`, `+0x64`), `modblock_set_bounds` (`0x352688`, `+0x6C`), `modblock_half_size` (`0x3526C0`, `+0x74`), `modblock_set_half_size` (`0x352700`, `+0x7C`), `modblock_moved` (`0x352918`, `+0x8C` as a truth), `modblock_place` (`0x352960`, `+0x1C`; no caller), `modblock_motion_done` (`0x352998`, `+0x34`) and `modblock_motion_after_done` (`0x3529D0`, `+0x3C`): `wrapper_tick`, once the object's `+0x7C` says so, runs `0x355210`, then if the motion modifier is done calls its `+0x3C` and the object's end (`+0x114` with 1).
- `modblock_second_pass` (`0x3527E8`, from `wrapper_tick`): each particle modifier's update (`+0x2C`), each RailModifier's `+0x1C`, then the motion modifier's `+0x24`. `modblock_draw` (`0x352898`, from `wrapper_draw_instance`): each particle modifier's draw (`+0x34`), then the motion modifier's `+0x5C` (the MultiSpline's copies).
- `modblock_set_property` (`0x352A08`, from `wrapper_set_property`; the value in `$f12`, the block, the key): the motion modifier's `+0x2C`, the UV scroll's (`0x35F5F8`), the TexFlip's (`0x35F060`), the BoostModifier's `+0x1C`, and each particle modifier's `+0x3C`.
- **`modifiers_reset`** (`0x352CF0`) and **`modifiers_step`** (`0x352D40`), native 69's modes 0 and 1: both walk only the **particle** list. Mode 0 calls each particle modifier's `+0x1C`, a stub but in the DynamicParticle, where it stops the emitting (`dynparticlemod_stop`); mode 1 asks each its `+0x14`, the kind, and destroys those that answer 3: the Halos. Neither touches the motion modifier (a Magnet), the UV scroll or the BoostModifier. So [scripts.md](scripts.md)'s "mode 0 resets each of its modifiers (the magnet back to its start), mode 1 ticks each once and destroys those that return 3" is wrong on both counts; the call site (`native_modifiers` `0x302348`, `0x302360`) passes the object's ModifierBlock (`+0x1C`).
- `modblock_remove_rails` (`0x352DC8`): with −1 every RailModifier destroyed (`+0x0C` with 3), else the first whose `+0x30` is the id. `modblock_has_rail` (`0x352EE0`, from `0x355900`): whether one has that id. `modblock_take_particles` (`0x352E60`, from `0x355AE8`): each modifier of another list stopped (`+0x1C`) and appended to this block's, the other list emptied.
- **Save** (`modblock_save` `0x352F10`): a 0x34-byte header (flags: 1 a motion modifier, 2 a UV scroll, 4 a TexFlip, 8 a BoostModifier, 0x10 particle modifiers, 0x20 RailModifiers; the motion modifier's kind `+0xD4`; the BoostModifier's `+0x2C`; the particle count; the rail count; the particle modifiers' kinds, a byte each, room for 32), then the motion modifier's `+0xDC`, the UV scroll's save (`0x35F860`), the TexFlip's (`0x35F150`), the BoostModifier's `+0x34`, each particle modifier's `+0x24` and each RailModifier's `+0x14`. `modifier_block_read` (`0x3531A0`, [world.md](world.md)) reads it back. More than 32 particle modifiers would write past the kinds (none has more than a few).

## The managed members and the object manager

- **Managed members** (the object base registers through them): `managed_load` (`0x354150`: vtable `0x491870`, into the manager at `0x4A5388` (`[gp+0x2918]`) by `0x3546D0`). The typed member (vtable `0x4917F0`): `typed_member_new` (`0x3541E8`: `managed_object_new`, `+0x10` the type, `+0x12` 0, the type's count in the table at `0x44ABF0` raised), `typed_member_load` (`0x354250`: the type read back, counted), `typed_member_destroy` (`0x3542D0`: uncounted, `managed_object_delete`), `typed_member_save` (`0x354410`). The object member (vtable `0x491770`): `object_member_new` (`0x354318`: `+0x14` a serial, DeadNodes (type 6) numbered by `[gp+0x2B0C]`, every other type by `[gp+0x2B08]`), `object_member_load` (`0x354388`), `object_member_destroy` (`0x3543E8`), `object_member_save` (`0x354448`: type, serial). `list_head_clear` (`0x354498`, from the modifiers' static initialiser): two words cleared.
- **The object manager**: `objects_new` (`0x3544A8`; the group count): the groups (0x44 bytes: `+0x00` flags, then two lists, each with a head and a tail node (managed nodes of 0x10 bytes, vtable `0x491870`) linked to each other). `objects_delete` (`0x354600`): every group cleared (`objects_clear`), the four nodes of each group destroyed, the array freed. `objects_draw` (`0x354B68`): each object of a group (`0x354970` the first, `0x3549C0` the next) drawn (`+0x24`). `objects_set_pending` (`0x354D28`): sets bit 0 of group k's flags, so objects registered while it is set go on its pending list (`0x3546D0`). (The row in [scripts.md](scripts.md), "Sets the groups' size (0x44)", is wrong: 0x44 is the stride.) `managed_unlink` (`0x354910`: a node out of its list when both neighbours are set) and `managed_unlink_clear` (`0x354940`: the same, its links cleared).

## The wrapper's other methods

Fields: `+0x1C` the ModifierBlock, `+0x20` the touch delay in ticks, `+0x24` a float (native 84, unused), `+0x28` set when it holds a replaced object's place.

- `wrapper_destroy` (`0x354E88`: the collision put back, `+0x18C`; the ModifierBlock destroyed; `object_base_destroy`). `wrapper_74` (`+0x74`, `0x354EE8`): the motion modifier's `+0x44`, 1 without one. `wrapper_alloc_block` (`0x354F30`: a ModifierBlock made). The slots' setters, each making the block first: `object_set_uvscroll` (`0x355018`), `object_set_texflip` (`0x355070`), `object_set_boostmod` (`0x3550C8`) (each freeing what was there) and `object_add_particlemod` (`0x355120`: pushed at the front of the particle list). `wrapper_second_pass` (`0x355210`): the block's second pass; `wrapper_tick` calls it after the object's `+0x7C`.
- **Touch delay** (`+0x14C`, `wrapper_set_touch_delay` `0x355320`, not a function in Ghidra): seconds × the game manager's rate, as an integer, into `+0x20`. `object_set_24` (`0x355340`, native 84): `+0x24` = parameter 1. `object_touch_delay` (`0x355350`, native 87): the object's `+0x14C` with parameter 1.
- **The modifiers' makers** (each allocates and adds through `object_add_modifier`, or through a slot's setter): `object_add_position` (`0x355380`: from a vector, `position_new` `0x356980`), `object_add_position_matrix` (`0x3553E0`: from a matrix, `position_new_matrix` `0x3569D8`), `object_add_parent` (`0x355440`, 0xB0 bytes, `parentmod_new`), `object_add_magnet` (`0x3554C0`, `magnet_new` with the instance), `object_add_slidefollow` (`0x355540`, not while `[gp+0x9EC]` is set), `object_add_spline` (`0x355598`, 0xF0 bytes, `0x358F28`), `object_add_multispline` (`0x3555F8`, 0x58 bytes, `0x359A50` with the instance), `object_add_uvscroll` (`0x355658`), `object_add_texflip` (`0x3556B8`, 0xE8 bytes, `0x35EB80`), `object_add_boostmod` (`0x355718`, 0x50 bytes), `object_add_particle` (`0x355778`, 0x1F0 bytes, `particlemod_new`), `object_add_halo` (`0x355978`, 0x40 bytes, `halo_new`).
- **A Debounce wrapping an object** (`debounce_wrap` `0x3559D8`, with the object that was there): an old object that takes modifiers hands its particle modifiers over (`wrapper_take_particles` `0x355AE8`: stopped and appended). If the old object's matrix (`+0xC4`) is the instance's own (`+0x10`), it is simply destroyed. Otherwise its matrix is kept, it is destroyed (the instance's flags kept as they were), a Position modifier is added at that matrix, `+0x28` set and the moving bounds run (`+0x194`): a Debounce over a moved object holds it where it was.
- **Draw** (`wrapper_draw_instance` `0x355D60`, `+0x24`, from `objects_draw` in object group 1's turn of `world_draw_object_groups` `0x230630`, the list walked from its head: newest first; read 2026-10-20): nothing unless the instance's location record (`+0x7D`, gp+0x16E0's list) is in state 6 with its page (`+0x7E`) in state 3; the ModifierBlock's draw (`modblock_draw`), a UV scroll's kind 7 adding flag 0x2000; nothing unless instance flag 4, nor while `+0x28` (a Debounce holding a replaced object's place). With moving bounds (`+0x164`, a motion modifier) those go through the view's box test (graphics `+0x2EC`) and no occluder; else the instance's box `+0x60`–`+0x74` does, then its sphere `+0x50` through `occluders_hide_sphere`. Outside returns; clipped adds 0x20 to the flags 0x400; then the draw (`+0x2FC`) with the UV scroll's matrix (flag 2) and the TexFlip's materials or the instance's (`+0x94`). Ported: `ssx3-game`'s `render/cull.rs` (the order since 2026-10-20, by the objects' serials as `Runtime::ticking`). A MeshAnim (`meshanim_draw` `0x3522D8`, below) tests nothing.
- **Matrices**: `+0xC4` (`wrapper_matrix` `0x355B40`): the motion modifier's `+0x94`, else the instance's (`+0x10`). `+0xCC` (`wrapper_draw_matrix` `0x355BF0`): the motion modifier's `+0x9C`, else its `+0x94`, else the instance's. `+0xE4` (`wrapper_e4` `0x355B88`): unless the motion modifier's `+0xBC` says it has done it, the object's own `+0xDC`.
- `+0x18C` (`wrapper_restore_bounds` `0x3562A8`): with a motion modifier, its bounds set back to the instance's own box (`+0x60`–`+0x74`) and the grid entry moved there. `+0x124` (`wrapper_set_property` `0x3565D0`): the block's, if any. `+0x64` (`wrapper_save` `0x3565F8`): `object_save`, `+0x20`, `+0x24`, `+0x28`, whether there is a block, the block's save.
- `+0xA4`–`+0xBC`, for a motion modifier of kind 2 (a MultiSpline; otherwise 0): `+0xA4` (`wrapper_has_multispline` `0x3566B8`) whether there is one; `+0xAC` (`0x356710`) and `+0xB4` (`0x356790`) raise and lower its counter `+0x34` (`0x35A598`, `0x35A5A8`); `+0xBC` (`0x356810`) reads it.
- **Object** (vtable `0x4907F0`): `object_load` (`0x356928`: the wrapper's load, `0x354DA0`) and `object_save` (`0x356960`: the wrapper's save). **Particle** (vtable `0x48E7D0`): `particle_load` (`0x3573E0`), `particle_save` (`0x357470`), the same.

## The motion modifiers' loads and saves

- **Position base** (vtable `0x48EF60`): `+0x10`/`+0x20` the bounds, `+0x30` the position, `+0x40` the half-size, `+0x44` dirty, `+0x50` the matrix. `position_new` (`0x356980`: the position, the identity with it as translation, dirty), `position_new_matrix` (`0x3569D8`: a matrix and its translation), `position_load` (`0x356A30`: the 0x40 bytes from `+0x10`; the identity, dirty, the translation coming at the next place), `position_place` (`+0x1C`, `0x356AB8`, not a function in Ghidra: the matrix's translation = the position, dirty cleared), `position_save` (`+0xDC`, `0x356AC8`: the 0x40 bytes).
- **ParentModifier** (vtable `0x48EE78`): `parentmod_new` (`0x356B00`: the Position base at the offset, `+0xA0` the parent, `+0x90` its model object), `parentmod_load` (`0x356B58`: the base, the model object, the parent by reference), `parentmod_save` (`0x356D40`).
- **Magnet** (vtable `0x48ED90`): `magnet_load` (`0x356E20`: the instance by reference, 0x50 bytes at `+0x10`, 0x40 at `+0x60`, `+0x50` 1), `magnet_reset` (`+0x1C`, `0x356FF0`, not a function in Ghidra: `+0x90` back to `+0x10`, `+0x50` cleared; reached only through `modblock_place`, which nothing calls, so it never runs), `magnet_save` (`0x357198`).
- **AvaSpline / slide follower** (vtable `0x48ECA8`): `slidefollow_load` (`0x357260`: the instance by reference (`+0x80`), 0x30 bytes at `+0x10`, then the matrix `+0x40` from `slide_instance_matrix` through `0x2D1A18`), `slidefollow_save` (`0x357310`).

## `MultiParticleMan`

Four slots (`[gp+0xF50]`). `multiparticles_new` (`0x357490`: the slots cleared, the manager kept), `multiparticles_delete` (`0x3574C8`: each slot's MultiParticle destroyed, `[gp+0xF50]` cleared), `multiparticles_tick` (`0x3576C0`: each slot's `multiparticle_tick`) and `multiparticles_draw` (`0x357718`: each `multiparticle_draw`), `multiparticles_save` (`0x357770`: per slot a word saying whether it is used, then `multiparticle_save`) and `multiparticles_load` (`0x3577F0`: cleared (`multiparticles_clear`), then per slot the word and, when set, a new MultiParticle read back, `multiparticle_load`).

A MultiParticle (0x50 bytes): `+0x04` the member count, `+0x08` its 0xD8-byte record, `+0x0C` the members (instance ids), `+0x10` its emitter (vtable at `+0x18C`), `+0x20` 0x20 bytes, `+0x40` 0x10 bytes. `multiparticle_destroy` (`0x357A68`: the record and the members freed, the emitter destroyed with 3, itself freed with bit 0), `multiparticle_remove_member` (`0x357CB8`, from `multiparticles_remove`: the member with that id replaced by the last, or −1 when it was the last), `multiparticle_save` (`0x357E48`: the first word, the count, the record, the emitter's state (`0x3705E8`), the 0x10 bytes at `+0x40`, the 0x20 at `+0x20`, and the members).

## What other docs get wrong

Noted here, not edited there:

- [scripts.md](scripts.md), *More natives* and the row for `0x3021B8`, and [deviations.md](../deviations.md) (*Course scripts*: "69's mode 0 (the magnet back to its start)"): native 69 doesn't reset or tick an object's modifiers in general. Both of its functions walk only the ModifierBlock's particle list. Mode 0 (`modifiers_reset`) stops each one, which only matters for a DynamicParticle. Mode 1 (`modifiers_step`) destroys the Halos, kind 3. A Magnet's reset (`magnet_reset`) is reached only through `modblock_place`, which has no caller.
- [scripts.md](scripts.md), *MeshAnim*: parameter 1 "(kept at `+0x6B0`, not read)" is read, by `meshanim_end` and `meshanim_wrapped_end`. Parameter 12 (`+0x24`, "−1, kept") is a fade-out time: `meshanim_draw` fades the pieces by the time left once it falls to it.
- [scripts.md](scripts.md), row `0x354D28` ("Sets the groups' size (0x44)"): it sets bit 0 of one group's flags, the pending switch (0x44 is the stride). The row for `0x350D88` ("index of") is the instance for an id.
- [scripts.md](scripts.md), the class table: Conveyor, Counter, FlexBridge, Fence, Floating, FloatRail, SpringRail and DeadFade are no longer "not read" (above). Fence is made by nothing a script calls: native 10 only asks `object_make_check`, and the Fence's maker from a hit has no caller. DeadFade is also made by `object_make_check` when it replaces an object.

## For the port

- **Native 69**: ported as read (2026-10-12): mode 0 stops the instance's DynamicParticles' emitting, mode 1 destroys its Halos; the UV scroll is no longer ticked.
- **A Debounce over an existing object** (`debounce_wrap` `0x3559D8`, native 1): ported (2026-10-12, `Runtime::debounce_wrap`): the object goes, its particle modifiers stay (a DynamicParticle stopped), and an instance it had moved is held where it was (`Runtime::holds`). Of the 861 instances whose event scripts make a Debounce on themselves (`bam.ssb`), 652 are the collectables (a Magnet from event 1: held where the magnet left them), 256 have an AnimObject or an Object with a UV scroll from event 1 (the animation and scroll stop while the Debounce lasts), 25 a SplineModifier from event 2. When the Debounce then ends, the instance comes back into activation only as the port's activation allows ([deviations](../deviations.md), *Course scripts*).
- **MeshAnim's parameter 12**: kept and its alpha computed (`MeshAnim::alpha`, 2026-10-12); 15 of the 593 MeshAnim calls in `bam.ssb` pass one (fourteen 0.5, one 360). Drawn (2026-10-12, `ssx3-game`'s `world/mod.rs`, `fade_pieces`): the pieces take the fade through `gfx_draw_model`'s two draws (a depth pre-pass, then mode 11 at FIX, `gs::ModelMaterial::faded`).
- **MeshAnim's draw waits for its textures** (`meshanim_draw` returns while any material's texture isn't loaded): this is invisible when everything is resident, as in the port.
- Nothing else in this range acts in a race. Conveyor, Counter, CrowdMan3d, FlexBridge, Fence, Floating, the flex rails, DeadFade and BoostModifier are never made from the world's scripts, and the loads and saves serve only the save states.

## Functions

| address | name | status | what it does |
|---|---|---|---|
| `0x340E30` | `collision_static_init` | read | The collision module's static initialiser (`0x33FBA0` with 1, 0xFFFF). |
| `0x341010` | `boost_load` | read | Boost from a stream: the object base's, then 0x30 bytes at `+0x20`. |
| `0x341070` | `boost_destroy` | read | Its vtable back, `object_base_destroy`. |
| `0x3414F8` | `boost_set_property` | read | Key 1: the time left back to the time. Not a function in Ghidra. |
| `0x341518` | `boost_save` | read | `object_save`, then the 0x30 bytes. |
| `0x341748` | `animobj_load` | read | AnimObject from a stream: the animated base's load, 0x1C bytes, flagged moved. |
| `0x3417B8` | `animobj_destroy` | read | The animated base's destructor; freed with bit 0. |
| `0x341A90` | `animobj_end` | read | `+0x114`: with its argument set, the instance's event-4 script. |
| `0x341C18` | `animobj_save` | read | The animated base's save, then 0x1C bytes. |
| `0x341DB0` | `teeter_load` | read | AnimTeeter from a stream: the animated base's load, 0x30 bytes, flagged moved. |
| `0x3421E0` | `teeter_save` | read | The animated base's save, then 0x30 bytes. |
| `0x342230` | `boostmod_new` | read | BoostModifier from native 24's record (unused). |
| `0x3422D0` | `boostmod_load` | read | From a stream: 0x30 bytes, the instance. |
| `0x342348` | `boostmod_tick` | read | Alive by mode and time; pushes or scales each touching rider. |
| `0x3424A8` | `boostmod_scale` | read | The velocity gains v × (factor + 1) × tick. |
| `0x342550` | `boostmod_push` | read | Toward the speed along the direction. |
| `0x342648` | `boostmod_set_property` | read | Key 600: the time left back to the time. Not a function in Ghidra. |
| `0x342668` | `boostmod_save` | read | The first word, 0x30 bytes, the instance. |
| `0x3427D8` | `debounce_load` | read | The wrapper's load, the count and what follows. |
| `0x342940` | `debounce_set_property` | read | The wrapper's set property. |
| `0x342A70` | `debounce_save` | read | The wrapper's save, the two words. |
| `0x342AD8` | `conveyor_new` | read | Speed, eight bytes, scroll rates; drawing to the object. |
| `0x342B98` | `conveyor_load` | read | 0x2C bytes from `+0x1C`. |
| `0x342BF8` | `conveyor_rail_motion` | read | A belt's (axis × hit `+0x10` × speed) or a wheel's motion at the hit. |
| `0x342FB0` | `conveyor_tick` | read | The UV scroll, wrapped at ±1. Not a function in Ghidra. |
| `0x343050` | `conveyor_draw` | read | Location check, view test, draw with the scroll as texture matrix. |
| `0x3431E0` | `conveyor_save` | read | The 0x2C bytes. |
| `0x343230` | `counter_new` | read | The count (parameter 1) and an empty mask. |
| `0x343288` | `counter_load` | read | The two words. |
| `0x3432E8` | `counter_tick` | read | At 0: −1 and its end. Not a function in Ghidra. |
| `0x343330` | `counter_set_property` | read | Keys 500 (each bit once), 501 (bits in order), 502 (always). Not a function in Ghidra. |
| `0x3434E0` | `counter_save` | read | The two words. |
| `0x343530` | `crowd3d_new` | read | Five empty slots; `[gp+0xF18]`. |
| `0x3435F0` | `crowd3d_destroy` | read | Every slot freed; `[gp+0xF18]` cleared. |
| `0x343688` | `crowd3d_clear` | read | Every slot freed and cleared. |
| `0x3436D0` | `crowd3d_unload_location` | read | Each slot drops a location's members. |
| `0x343728` | `crowd3d_add` | read | Native 80's member: a slot by model, a pair, a random frame. |
| `0x343A00` | `crowd3d_remove` | read | A member out; the slot freed when empty. |
| `0x343B90` | `crowd3d_tick` | read | Each used slot's tick. |
| `0x343C00` | `crowd3d_draw` | read | Each used slot's draw. |
| `0x343C70` | `crowd3d_save` | read | Model ids and used slots' 0x10C bytes. |
| `0x343D08` | `crowd3d_load` | read | Cleared, then read back and rebuilt. |
| `0x343DA8` | `crowd_slot_clear` | read | A slot's counts, clock, ids and pointers reset. |
| `0x343E10` | `crowd_slot_free` | read | `crowd_slot_release`. |
| `0x343E30` | `crowd_slot_start` | read | The instance, clock 0, step 1/60; the build. |
| `0x343E70` | `crowd_slot_build` | read | Matrices, animators, material table (the 0xFFFF slip). |
| `0x3441F8` | `crowd_slot_set_frame` | read | Each animated material's frame k. |
| `0x3442C8` | `crowd_slot_release` | read | Animators destroyed, matrices freed. |
| `0x344360` | `crowd_slot_unload_location` | read | Members of a location out. |
| `0x3444B8` | `crowd_slot_tick` | read | Clock, animators sampled, matrices. |
| `0x344568` | `crowd_slot_matrices` | read | Animator or rest matrices down the hierarchy, scaled translations. |
| `0x3448E0` | `crowd_slot_draw` | read | Each shown member drawn with the slot's matrices and its frame. |
| `0x344A88` | `crowd_slot_save` | read | 0x10C bytes. |
| `0x344AC0` | `crowd_slot_load` | read | 0x10C bytes, released and rebuilt. |
| `0x344DE8` | `spline_in_view` | read | The view test of a spline's box (no caller found). |
| `0x344EF8` | `spline_draw` | read | A spline's segments in view drawn as lines (a MultiSpline's parameter 10: the cables). |
| `0x345000` | `splineref_save` | read | The id and segment index. |
| `0x345038` | `splineref_load` | read | Id and index; the segment and length found again. |
| `0x345100` | `splineseg_in_view` | read | The view test of a segment's box. |
| `0x3451C8` | `link_push_front` | read | A two-word link put first. |
| `0x3451E8` | `link_push_back` | read | A two-word link put last. |
| `0x345228` | `link_remove` | read | A link out, its words cleared. |
| `0x345260` | `pmod_base_new` | read | The particle modifier base: object, vtable, counted. |
| `0x345290` | `pmod_base_load` | read | The object by reference, counted. |
| `0x3452F0` | `pmod_base_destroy` | read | Uncounted, unlinked, freed with bit 0. |
| `0x345358` | `pmod_base_save` | read | The object reference. |
| `0x345470` | `particlemod_load` | read | Done flag; record, matrix, emitter while not done. |
| `0x345598` | `particlemod_destroy` | read | Record freed, emitter destroyed, the base's. |
| `0x3456B8` | `particlemod_save` | read | Done flag; record, matrix, emitter while not done. |
| `0x345848` | `dynparticlemod_load` | read | 0x50 bytes; record, emitter set up and ticked once while not done. |
| `0x345950` | `dynparticlemod_destroy` | read | Record freed, emitter destroyed, the base's. |
| `0x345B28` | `dynparticlemod_stop` | read | `+0x14` = 1. Not a function in Ghidra. |
| `0x345B68` | `dynparticlemod_save` | read | 0x50 bytes; record and emitter while not done. |
| `0x345C88` | `halo_load` | read | 0x30 bytes, counted. |
| `0x345CF0` | `halo_destroy` | read | Uncounted, the base's. |
| `0x345DC8` | `halo_save` | read | 0x30 bytes. |
| `0x345E18` | `flexbridge_new` | read | Nodes from the quad's long side; mesh built, nodes placed; drawing and collision to the object. |
| `0x345FA8` | `flexbridge_load` | read | Nodes, mesh, 0x30 bytes, mesh updated. |
| `0x346030` | `flexbridge_destroy` | read | Arrays and mesh freed, grid entry restored. |
| `0x346168` | `flexbridge_build` | read | The dynamic mesh: 2n vertices along the quad's edges, faces, bounds. |
| `0x346800` | `flexbridge_place_nodes` | read | Nodes at the strip's middle; the two half-widths. |
| `0x346900` | `flexbridge_rail_weight` | read | A force into node k/2's force and torque. |
| `0x346B98` | `flexbridge_rail_motion` | read | Node k/2's velocity and twist at the hit. |
| `0x346D30` | `flexbridge_query` | read | `mesh_query` against the strip in the object's frame. |
| `0x347070` | `flexbridge_tick` | read | The spring step, the mesh update. |
| `0x3470A0` | `flexbridge_update_mesh` | read | Vertices from nodes and twist, normals, bounds, the mesh. |
| `0x347648` | `flexbridge_draw` | read | Location and view checks; the mesh drawn under a pushed render state. |
| `0x347800` | `flexbridge_save` | read | Nodes, 0x30 bytes. |
| `0x347858` | `flexrail_new` | read | Node count, mask, segments, tube. |
| `0x347970` | `flexrail_load` | read | 0x30 bytes, segments, tube. |
| `0x347A58` | `flexrail_destroy` | read | Segments, tube; the object base's. |
| `0x347AD0` | `flexrail_tick` | read | Physics, segments, bounds and grid. |
| `0x347B20` | `flexrail_move_bounds` | read | Bounds, grid entry moved. |
| `0x347B90` | `flexrail_draw` | read | View test, debug colours; draws nothing. |
| `0x347D58` | `flexrail_nearest` | read | Chords, then golden-section search per segment; the hit. |
| `0x348608` | `flexrail_save` | read | 0x30 bytes. |
| `0x348658` | `flexrail_grid_insert` | read | A kind-3 entry into the octree. |
| `0x348710` | `flexrail_grid_remove` | read | Out of the octree, empty node freed. |
| `0x348860` | `floatrail_new` | read | Nodes at their objects; segments, bounds, grid. |
| `0x348A68` | `floatrail_load` | read | Three words, nodes; segments, bounds, grid. |
| `0x348B78` | `floatrail_destroy` | read | Grid, nodes, the base's. |
| `0x348BD8` | `floatrail_bounds` | read | The nodes' box ± 200. |
| `0x348CE8` | `floatrail_node_place` | read | Place and rest from the object's matrix. |
| `0x348D70` | `floatrail_segments` | read | Catmull-Rom coefficients through the nodes. |
| `0x349260` | `floatrail_rail_weight` | read | Force split (1 − t, t) between the segment's nodes. Not a function in Ghidra. |
| `0x349308` | `floatrail_rail_motion` | read | Velocity t v(j) + (1 − t) v(j+1). Not a function in Ghidra. |
| `0x3493B0` | `floatrail_update` | read | Springs to rest, damping, force; Euler. |
| `0x349598` | `floatrail_save` | read | Three words, nodes. |
| `0x349610` | `springrail_new` | read | Nodes, rest offsets, segments, bounds, grid. |
| `0x349878` | `springrail_load` | read | Three words, nodes, segments, grid. |
| `0x349980` | `springrail_destroy` | read | Grid, nodes, the base's. |
| `0x3499E0` | `springrail_bounds` | read | The nodes' box ± 200. |
| `0x349AF0` | `springrail_node_place` | read | Place from the object's matrix. |
| `0x349B78` | `springrail_segments` | read | Catmull-Rom coefficients (0x60-byte nodes). |
| `0x34A030` | `springrail_rail_weight` | read | Torque F × R shared along the chain. Not a function in Ghidra. |
| `0x34A300` | `springrail_rail_motion` | read | Velocity from each segment's bend rate up to j. Not a function in Ghidra. |
| `0x34A390` | `springrail_update` | read | Bends, rates; the chain rebuilt. |
| `0x34A6D8` | `springrail_save` | read | Three words, nodes. |
| `0x34A930` | `flag_load` | read | The object base; the group comes back with the manager. |
| `0x34A968` | `flag_destroy` | read | Out of its group, `object_base_destroy`. |
| `0x34A9C0` | `flag_save` | read | `object_save`. |
| `0x34A9E0` | `flag_draw` | read | `jr ra`: the manager draws flags. Not a function in Ghidra. |
| `0x34A9E8` | `flag_params_init` | read | Model id −1, count 0. |
| `0x34AA00` | `flag_group_init` | read | Cleared; the alternating parity. |
| `0x34AA80` | `flag_group_destroy` | read | Freed with bit 0. |
| `0x34AAB0` | `flag_group_matches` | read | Same model and the same 0x58 parameter bytes. |
| `0x34AC30` | `flag_group_remove` | read | A member out; freed when empty. |
| `0x34B280` | `flag_group_free` | read | Mesh released, vertices freed. |
| `0x34B478` | `flag_group_draw` | read | Debug switch; each shown member drawn with the shared mesh and scroll. |
| `0x34BDA8` | `flag_group_save` | read | 0x60 bytes, members. |
| `0x34BE40` | `flag_group_load` | read | 0x60 bytes, members; rebuilt. |
| `0x34BF80` | `flagman_destroy` | read | The 15 groups, `managed_object_delete`. |
| `0x34C0C8` | `flagman_remove` | read | The instance out of its group. |
| `0x34C2C0` | `flagman_draw` | read | Each group in use. |
| `0x34C310` | `flagman_save` | read | All 15 groups. |
| `0x34C360` | `flagman_load` | read | All 15 groups. |
| `0x34C3B0` | `fence_new_hit` | read | A Fence from a hit, kicked, passed on (no caller). |
| `0x34C580` | `fence_new` | read | A Fence from a neighbour's record, built, kicked, countdowns 4. |
| `0x34C648` | `fence_destroy` | read | Mesh released, `object_base_destroy`. |
| `0x34C6B0` | `fence_load` | read | 0x24 bytes, built again. |
| `0x34C748` | `fence_pass_on` | read | The wobble to a neighbour: a new Fence or a kick. |
| `0x34C8B0` | `fence_kick_arm` | read | A kick, a countdown armed. |
| `0x34C910` | `fence_tick` | read | Countdowns, the bend's swing and decay, the end. |
| `0x34CA60` | `fence_bend` | read | Half-sine offsets into the mesh. |
| `0x34CCB0` | `fence_build` | read | The 8 × 2 strip from the quad. |
| `0x34D118` | `fence_touch` | read | A kick from a touch. |
| `0x34D1B8` | `fence_kick` | read | Amplitude up to 1; the rate's sign. |
| `0x34D240` | `fence_draw` | read | Location, view test, mesh drawn. |
| `0x34D428` | `fence_save` | read | 0x24 bytes. |
| `0x34D590` | `anim_base_load` | read | Wrapper load, matrices, animators rebuilt, 0x14 bytes, 4 dropped, sampled. |
| `0x34D670` | `anim_base_destroy` | read | Matrices, animators, motion table freed; the wrapper's destructor. |
| `0x34D7E0` | `anim_object_matrices` | read | `+0x10C`: each object from its animator or rest matrix, scaled translation, under its parent. |
| `0x34DDE8` | `anim_animator_matrix` | read | Animator j's matrix, or the identity. |
| `0x34DEA0` | `anim_base_save` | read | Wrapper save, 0x14 bytes, 4 uninitialised bytes. |
| `0x34E720` | `floating_new` | read | Springs and gains from native 14; rest height; matrices. |
| `0x34E850` | `floating_load` | read | Wrapper, box flag, 0x48 bytes, matrices. |
| `0x34E930` | `floating_destroy` | read | Box out, matrices freed, the wrapper's. |
| `0x34E980` | `floating_make_box` | read | A 0x30-byte box with the half-size. |
| `0x34E9D0` | `floating_free_box` | read | The box freed. |
| `0x34EA08` | `floating_moving_bounds` | read | Place ± half-size into the grid, or the wrapper's. |
| `0x34EB10` | `floating_restore_box` | read | The instance's own box back; the box freed. |
| `0x34EBE8` | `floating_matrices` | read | Roots tilted and lifted to the height; children at rest. |
| `0x34F0C8` | `floating_rail_weight` | read | A force into push and two torques. |
| `0x34F258` | `floating_rail_motion` | read | Wrapper's, then height rate and tilt rates at the hit. |
| `0x34F3F8` | `floating_tick` | read | Height and tilt springs, ±80°. Not a function in Ghidra. |
| `0x34F550` | `floating_save` | read | Wrapper, box flag, 0x48 bytes. |
| `0x350160` | `model_has_track` | read | Whether any model object has a track. |
| `0x350218` | `deadfade_new` | read | Record, alpha and scroll steps, matrices from the replaced object or at rest. |
| `0x350660` | `deadfade_load` | read | The object base only. |
| `0x3506A8` | `deadfade_destroy` | read | Matrices freed, `object_base_destroy`. |
| `0x350700` | `deadfade_tick` | read | Scroll; alpha down, then `deadnode_by_mode`. |
| `0x350758` | `deadfade_end` | read | `deadnode_by_mode` at once. |
| `0x350780` | `deadfade_draw` | read | Faded draw with the scrolled texture matrix. |
| `0x350938` | `deadfade_save` | read | `object_save` only. |
| `0x3509D0` | `hide_load` | read | The object base, Hide's vtable. |
| `0x350A08` | `hide_save` | read | `object_save`. |
| `0x350AA0` | `restorenode_load` | read | The object base, RestoreNode's vtable. |
| `0x350AD8` | `restorenode_save` | read | `object_save`. |
| `0x350BE8` | `instman_destroy` | read | The array freed. |
| `0x350C38` | `instman_take` | read | The first free instance, stamped (no empty check). |
| `0x350C98` | `instman_claim` | read | A given id's free instance. |
| `0x350D28` | `instman_free` | read | Onto the free list. |
| `0x350D38` | `instman_copy` | read | 0xA0 bytes copied, id kept. |
| `0x350D88` | `instman_by_id` | read | The instance for an id of this location. |
| `0x350DF8` | `animator_new` | read | Base vtable, cleared, track, sampled. |
| `0x350E60` | `animator_set_track` | read | Track and rest values. |
| `0x350E98` | `animator_init` | read | Cleared. |
| `0x350ED8` | `animator_save` | read | 0x40 bytes (no caller). |
| `0x350F10` | `animator_load` | read | 0x40 bytes (no caller). |
| `0x350F48` | `animator_matrix_new` | read | The matrix kind (no caller). |
| `0x351410` | `animator_premultiply` | read | Matrix = given × own. |
| `0x3514D8` | `animator_plain_new` | read | The `0x490420` kind (no caller). |
| `0x351528` | `animator_plain_sample` | read | `anim_track_sample`. |
| `0x351548` | `channel_segment` | read | The segment holding a time, from a cursor. |
| `0x351C30` | `meshanim_load` | read | The object base, 0xC bytes; time −1 (over). |
| `0x351CD0` | `meshanim_destroy` | read | `object_base_destroy`. |
| `0x352248` | `meshanim_wrapped_end` | read | Parameter 1: 0 a DeadNode, else the instance restored and the object gone. |
| `0x3522D8` | `meshanim_draw` | read | Pieces from quaternions and places; textures loaded; parameter 12 fades. |
| `0x352520` | `meshanim_save` | read | 0xC bytes. |
| `0x352570` | `modblock_new` | read | All slots and lists empty. |
| `0x3525B0` | `modblock_destroy` | read | Every slot and list freed. |
| `0x352650` | `modblock_bounds` | read | The motion modifier's `+0x64`. |
| `0x352688` | `modblock_set_bounds` | read | Its `+0x6C`. |
| `0x3526C0` | `modblock_half_size` | read | Its `+0x74`. |
| `0x352700` | `modblock_set_half_size` | read | Its `+0x7C`. |
| `0x3527E8` | `modblock_second_pass` | read | Particles' update, rails' `+0x1C`, motion `+0x24`. |
| `0x352898` | `modblock_draw` | read | Particles' draw, motion `+0x5C`. |
| `0x352918` | `modblock_moved` | read | The motion modifier's `+0x8C`. |
| `0x352960` | `modblock_place` | read | Its `+0x1C` (no caller). |
| `0x352998` | `modblock_motion_done` | read | Its `+0x34`. |
| `0x3529D0` | `modblock_motion_after_done` | read | Its `+0x3C`. |
| `0x352A08` | `modblock_set_property` | read | Motion, UV scroll, TexFlip, Boost, particles. |
| `0x352B98` | `modblock_free_motion` | read | The motion modifier destroyed. |
| `0x352BE0` | `modblock_free_uvscroll` | read | The UV scroll freed. |
| `0x352C18` | `modblock_free_texflip` | read | The TexFlip freed. |
| `0x352C50` | `modblock_free_boost` | read | The BoostModifier destroyed. |
| `0x352C98` | `modblock_free_particles` | read | Every particle modifier destroyed. |
| `0x352CF0` | `modifiers_reset` | read | Native 69 mode 0: each particle modifier's stop (only the DynamicParticle's does anything). |
| `0x352D40` | `modifiers_step` | read | Native 69 mode 1: the Halos (kind 3) destroyed. |
| `0x352DC8` | `modblock_remove_rails` | read | All RailModifiers, or the one with an id. |
| `0x352E60` | `modblock_take_particles` | read | Another list's particle modifiers stopped and appended. |
| `0x352EE0` | `modblock_has_rail` | read | Whether a RailModifier has the id. |
| `0x352F10` | `modblock_save` | read | Header with flags, kinds and counts; each part's save. |
| `0x353870` | `springnodes_init` | read | No array. |
| `0x353880` | `springnodes_destroy` | read | The array freed. |
| `0x3538D0` | `springnodes_setup` | read | The header from native 11's record; the array. |
| `0x353948` | `springnodes_load` | read | Header, array. |
| `0x3539C8` | `springnodes_alloc` | read | n zeroed nodes. |
| `0x353A88` | `springnodes_step` | read | Springs, torsion, gravity −980, semi-implicit integration. |
| `0x3540A0` | `springnodes_save` | read | Header, array. |
| `0x354150` | `managed_load` | read | A managed object read back into the manager. |
| `0x3541E8` | `typed_member_new` | read | Type kept and counted (`0x44ABF0`). |
| `0x354250` | `typed_member_load` | read | Type read, counted. |
| `0x3542D0` | `typed_member_destroy` | read | Uncounted, `managed_object_delete`. |
| `0x354318` | `object_member_new` | read | A serial, DeadNodes counted apart. |
| `0x354388` | `object_member_load` | read | Type and serial read. |
| `0x3543E8` | `object_member_destroy` | read | The typed member's. |
| `0x354410` | `typed_member_save` | read | The type. |
| `0x354448` | `object_member_save` | read | Type, serial. |
| `0x354498` | `list_head_clear` | read | Two words cleared. |
| `0x3544A8` | `objects_new` | read | Groups with head and tail nodes. |
| `0x354600` | `objects_delete` | read | Groups cleared, nodes destroyed, freed. |
| `0x354910` | `managed_unlink` | read | A node out of its list. |
| `0x354940` | `managed_unlink_clear` | read | Out, links cleared. |
| `0x354B68` | `objects_draw` | read | Each object of a group drawn. |
| `0x354D28` | `objects_set_pending` | read | A group's bit 0 set (new objects pend). |
| `0x354E88` | `wrapper_destroy` | read | Collision back, block destroyed, the base's. |
| `0x354EE8` | `wrapper_74` | read | The motion modifier's `+0x44`, else 1. |
| `0x354F30` | `wrapper_alloc_block` | read | A ModifierBlock. |
| `0x355018` | `object_set_uvscroll` | read | The UV scroll slot. |
| `0x355070` | `object_set_texflip` | read | The TexFlip slot. |
| `0x3550C8` | `object_set_boostmod` | read | The BoostModifier slot. |
| `0x355120` | `object_add_particlemod` | read | Into the particle list. |
| `0x355210` | `wrapper_second_pass` | read | The block's second pass. |
| `0x355320` | `wrapper_set_touch_delay` | read | Seconds to ticks. Not a function in Ghidra. |
| `0x355340` | `object_set_24` | read | Native 84's word. |
| `0x355350` | `object_touch_delay` | read | Native 87: `+0x14C`. |
| `0x355380` | `object_add_position` | read | A Position at a vector. |
| `0x3553E0` | `object_add_position_matrix` | read | A Position at a matrix. |
| `0x355440` | `object_add_parent` | read | A ParentModifier. |
| `0x3554C0` | `object_add_magnet` | read | A Magnet. |
| `0x355540` | `object_add_slidefollow` | read | A slide follower unless the slides are off. |
| `0x355598` | `object_add_spline` | read | A SplineModifier. |
| `0x3555F8` | `object_add_multispline` | read | A MultiSplineModifier. |
| `0x355658` | `object_add_uvscroll` | read | A UV scroll. |
| `0x3556B8` | `object_add_texflip` | read | A TexFlip. |
| `0x355718` | `object_add_boostmod` | read | A BoostModifier. |
| `0x355778` | `object_add_particle` | read | A ParticleModifier. |
| `0x355978` | `object_add_halo` | read | A HaloModifier. |
| `0x3559D8` | `debounce_wrap` | read | The old object's particles taken; a moved one held by a Position. |
| `0x355AE8` | `wrapper_take_particles` | read | Another object's particle modifiers moved over. |
| `0x355B40` | `wrapper_matrix` | read | `+0xC4`: motion `+0x94` or the instance's. |
| `0x355B88` | `wrapper_e4` | read | `+0xE4`: own `+0xDC` unless the motion modifier did it. |
| `0x355BF0` | `wrapper_draw_matrix` | read | `+0xCC`: motion `+0x9C`, `+0x94`, or the instance's. |
| `0x3562A8` | `wrapper_restore_bounds` | read | `+0x18C`: bounds and grid back to the instance's box. |
| `0x3565D0` | `wrapper_set_property` | read | The block's set property. |
| `0x3565F8` | `wrapper_save` | read | Base, three words, the block. |
| `0x3566B8` | `wrapper_has_multispline` | read | `+0xA4`. |
| `0x356710` | `wrapper_multispline_hold` | read | `+0xAC`: its counter up. |
| `0x356790` | `wrapper_multispline_release` | read | `+0xB4`: its counter down. |
| `0x356810` | `wrapper_multispline_count` | read | `+0xBC`: its counter. |
| `0x356928` | `object_load` | read | The wrapper's load. |
| `0x356960` | `object_save_wrapper` | read | The wrapper's save. |
| `0x356980` | `position_new` | read | At a vector. |
| `0x3569D8` | `position_new_matrix` | read | At a matrix. |
| `0x356A30` | `position_load` | read | 0x40 bytes; identity, dirty. |
| `0x356AB8` | `position_place` | read | Translation from the position. Not a function in Ghidra. |
| `0x356AC8` | `position_save` | read | 0x40 bytes. |
| `0x356B00` | `parentmod_new` | read | Position base, parent, model object. |
| `0x356B58` | `parentmod_load` | read | Base, model object, parent. |
| `0x356D40` | `parentmod_save` | read | Base, model object, parent. |
| `0x356E20` | `magnet_load` | read | Instance, 0x50 and 0x40 bytes. |
| `0x356FF0` | `magnet_reset` | read | Back to the start (never called). Not a function in Ghidra. |
| `0x357198` | `magnet_save` | read | Instance, 0x50 and 0x40 bytes. |
| `0x357260` | `slidefollow_load` | read | Instance, 0x30 bytes, matrix from the slide. |
| `0x357310` | `slidefollow_save` | read | Instance, 0x30 bytes. |
| `0x3573E0` | `particle_load` | read | The wrapper's load. |
| `0x357470` | `particle_save` | read | The wrapper's save. |
| `0x357490` | `multiparticles_new` | read | Four empty slots; `[gp+0xF50]`. |
| `0x3574C8` | `multiparticles_delete` | read | Each MultiParticle destroyed. |
| `0x3576C0` | `multiparticles_tick` | read | Each slot's tick. |
| `0x357718` | `multiparticles_draw` | read | Each slot's draw. |
| `0x357770` | `multiparticles_save` | read | Used flags and each MultiParticle. |
| `0x3577F0` | `multiparticles_load` | read | Cleared; each used slot read back. |
| `0x357A68` | `multiparticle_destroy` | read | Record, members, emitter freed. |
| `0x357CB8` | `multiparticle_remove_member` | read | A member id out (swapped with the last). |
| `0x357E48` | `multiparticle_save` | read | Word, count, record, emitter, two blocks, members. |
