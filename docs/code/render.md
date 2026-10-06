# The renderer: draw lists, culling, terrain and model drawing, render states

From the GameModule's draw down to the GS registers (PLAN.md Phase A, first pass, 2026-10-06). Area `render` and `render-world` (`0x364000`–`0x394000`), plus the world's draw-list code next to the GameModule (`0x229E10`–`0x22C820`) and the render-state code just below the area (`0x361F40`–`0x363D08`), which decide what is drawn. Read: what is culled, the terrain's LOD and its two passes, the model draw's material states, the render-state word and the draw order. Not read yet: most of the graphics manager's methods, the VU1 programs past the parts quoted, fog, the sky, the font and UI drawing.

## Objects

| Object | Where | |
|---|---|---|
| Graphics manager (`PS2GraphicsMan`, 0x75E0 bytes) | `[gp−0x854]` (also `[gp−0x850]`, `[gp+0x2B10]`) | `gfx_new` `0x375548`, `gfx_construct` `0x394DD8` (base `0x368CC0`), vtable `0x492BD0` at `+0x10D8` (about 124 methods), `gfx_init` (vtable `+0x14`). Fields below. |
| Draw list (0x6B100 bytes) | `gfx+0x18F0` | Built by `0x3948A0`; holds the frame's draw records (below). |
| Texture manager (0x6740 bytes) | `gfx+0x18F4` | Two GS-memory pools (`+0x1F60`, `+0x4350`). |
| Bézier manager (`PS2BezierMan`, 0x9C90 bytes) | `[gp+0x1170]` | `bezier_man_new` `0x38AA48`, vtable `0x4930D0` at `+0x04`: the terrain patches (below). |
| Light manager (`LightMan`, 0x14 bytes) | `[gp+0x2B1C]` | `lightman_new` `0x38D720` (from `ssx_game_init`), vtable `0x492FC0`. Its light setters are empty (below). |
| Occluder manager (0x114 bytes) | `GameModule+0x8C` | Built by `0x2423D8`; `occluder_select` (below). |
| World (0x18 bytes, tag `World`) | `GameModule+0x10` | Built by `0x3A61D8` (streaming area); its first word is the table the draw test reads. |

| Graphics manager field | |
|---|---|
| `+0x0E84` | the **render-state stack**: a pointer to the current 20-byte state (below); a push copies it 0x14 bytes up |
| `+0x5800`, `+0x58A0` | two clip matrices: the guard band and the view (model draw, `vtable +0x2EC` tests a box against either) |
| `+0x5920` | a scale vector for the depth sort key |
| `+0x5A00` | the packet write pointer (DMA, ORed with `0x30000000`: uncached accelerated) |
| `+0x59C0` | the number of views (split screen) |
| `+0x6AE0` | the background colour, RGB bytes (`vtable +0x7C`, `0x388BE8`, from floats × 255; black at start-up); the frame's clear (`0x382630`) fills the screen with sprites of it |
| `+0x6B90` | set when the frame's packet is open; most draws call `0x37D4A8` first when it isn't |

## What is drawn: the world's draw lists

The GameModule's draw (`0x22AFF8`, not a Ghidra function: disassemble from the ELF) sets up the camera, then per view calls `world_draw_view_cull` (`0x22ADC8`) with a context on its stack, the octree roots (`GameModule+0x20`), the occluder manager (`+0x8C`), the view and the World (`+0x10`). It then draws the lists: `0x230630`, the crowd's flashes, `0x343C00`, `0x357718`, the riders (the race world's `+0xCC` vtable `+0x24`, under render kind 2), `world_draw_instance_list` (`0x22C068`), `world_draw_object7_list` (`0x22C6F8`), `world_draw_object8_list` (`0x22C780`), `world_draw_patch_list` (`0x22C610`).

**`world_draw_view_cull`** copies the view matrix (graphics manager `vtable +0x15C`) and `gfx+0x5800` into the context, picks the occluders (`occluder_select`), loads both clip matrices into VU0 memory (`vu0_load_clip_matrices` `0x229F20`, qwords 64–71), then walks the octree from each of eight roots (`root +0x10 + 0x14·k`: `[level, x, y, z]`, then the node) with `world_octree_cull` (`0x22A820`), and finally sorts the nodes' contents into lists (table below).

**The octree.** A node: `+0x00`–`+0x1C` eight children, `+0x20` its instances, `+0x24` its patches, `+0x28` other objects (a type word at `+0x08`: 7 or 8), each a list linked through its first word. A cell at level L is a cube of 2^L cm (the exponent is built straight into a float: (L + 127) << 23) at `(x, y, z) × 2^L`; the walk stops at level 11 (20.48 m). Per cell, VU0 (`VCALLMS 0x570`) clips its box against the view frustum: wholly outside, the cell and everything below it are skipped; wholly inside, it goes on the **inside** list (context `+0x98`, count `+0x94`, up to 512) and its children are walked without the frustum test; crossing, on the **crossing** list (`+0x109C`, count `+0x1098`, 512) and its children are tested again. Then each active occluder (below) tests the cell's bounding sphere (centre at the cell's middle, radius 2^L × `[gp−0x51E8]`, or `[gp−0x51EC]` for inside cells): inside an occluder's volume the cell is dropped; wholly outside it the occluder is dropped for the cell's children (its mask bit cleared).

**Occluders** (`occluder_select`, `0x242498`, partly read). The manager keeps a linked list of occluders (`+0xBC` the next; `+0x50` a plane; `+0xA0`–`+0xB8` a box). An occluder is a candidate when its box overlaps the view's box, it passes the frustum test (`vtable +0x2EC`) and the camera lies on the back of its plane (dot ≤ 0). Candidates are sorted by squared distance from the camera (`qsort`, `0x418AE8`, comparator `0x242850`) and **only the nearest two** are used (`+0x10C` = min(count, 2), mask `+0x110`); `0x242888` builds each one's volume as five planes and `0x229F78` stores them in VU0 memory (80 + 5k). Where the occluders come from (probably the world's kind-11 "vis curtain" blocks) is not read.

**The per-object tests** run on the nodes' contents, pipelined: each call reads the VU0 result of the previous object (`CFC2 vi1`), starts the test for the current one and files the previous one by the result; a final call with no object files the last. VU0 routine `0xDB8` (VU0 pair 439) takes the object's box (`vf20`, `vf21`), its sphere (`vf22`) and the occluder mask (`vi14`):

| Result | Meaning | Where the object goes |
|---|---|---|
| 0 | box inside the view frustum | the unclipped list |
| 3 | box crosses the frustum but lies inside the guard band (clip matrix 68–71) | the unclipped list |
| 4 | box crosses the guard band | the clipped list |
| 1 | box wholly outside one frustum plane | nowhere |
| 2 | sphere inside an occluder's five planes | nowhere |

Objects in inside cells skip the frustum and take only the occluder test (VU0 routine `0xEF0`: 2 drops it).

| List (context offset, count) | Capacity | Filled from | Drawn by |
|---|---|---|---|
| instances, unclipped (`+0x20A0`, `+0x209C`) | 2,048 | results 0, 3; inside cells | `world_draw_instance_list` |
| instances, clipped (`+0x40A4`, `+0x40A0`) | 1,024 | result 4 | same, with draw flag 0x20 |
| patches, unclipped (`+0x50AC`, `+0x50A8`) | 2,048 | results 0, 3; inside cells | `world_draw_patch_list` |
| patches, clipped (`+0x70B0`, `+0x70AC`) | 512 | result 4 | same, clipped |
| type-7 objects (`+0x78B8`, `+0x78B4`; clipped `+0x7AC0`, `+0x7ABC`) | 128, 64 | as above | `GameModule+0x18` (an effects manager, `0x2DBCC0`) |
| type-8 objects (`+0x7BC4`, `+0x7BC0`; `+0x7FC8`, `+0x7FC4`) | | no test | `GameModule+0x1C` (`0x2E2CC0`–`0x2E2DF8`) |

No capacity check was seen on these appends.

### The instance draw test (`0x229FB8`, read in full)

Not a Ghidra function; disassembled from the ELF. An instance is considered only when:
1. its flags `+0x08` have both 1 and 2 (1 from its scripts entry, 2 set at load and cleared by Hide and DeadNode: [scripts.md](scripts.md), *Instance flags*);
2. **and** either its byte `+0x7D` is 0xFF, or both of: the word at `T + 8·b + 0x24` is 6 (b = byte `+0x7D`) and the word at `T + 0x18·h + 0x3F0` is 3 (h = i16 `+0x7E`), T being the World's first word. On disc, `+0x7C`–`+0x7F` are the "4 bytes" after the instance's own id ([world.md](../formats/world.md) §8; the first instance of location 1 has `00 01 0001`). These look like streaming states (a location loaded, a block of it loaded); what writes 6 and 3 is not read.

Then the box and sphere test above. **Nothing in the test looks at textures or materials.** The port's hiding of meshes by texture 17 or 137 has no counterpart here: the game draws an instance with flags 1 and 2 whatever its textures, if it streams in and is on screen. (The 63 instances with only helper textures and flag 1, `roadflare` and `EZseqEmit` among them, would be drawn unless something clears their flag 2; open.)

Patches pass the same streaming test from their own bytes (`world_patch_cull` `0x22A118`): byte `+0x155`, i16 `+0x156` (the patch block's "4 unknown" bytes at `+0x154`), **but a negative `+0x156` fails** (for instances, 0xFF at `+0x7D` passes). Patches use their box `+0x158`–`+0x16C` and sphere `+0x140`; type-7 objects their box `+0x68`–`+0x7C` and sphere `+0x50`.

### Drawing the instance lists

`world_draw_instance_list` (`0x22C068`) sets the render state's second texture (`+0x12`) from `gfx+0xF50 + 4·gfx[+0x24]` (the environment map, presumably one per view), clamps the second context's texture both ways (word 0 `|= 0x30`) and sets ALPHA_2 to mode 17 (word 1 bits 7–11 = 0x11), then calls the graphics manager's `vtable +0x304` (`gfx_draw_instance`, `0x369778`) for each instance with draw flags 0xC00 (0x400 when the GameModule's `+0x84` → `+0x10` says more than one player), ORed with 0x20 for the clipped list. `gfx_draw_instance` calls `vtable +0x2FC`, `gfx_draw_model` (below), with the instance, its material table `+0x94`, its matrix `+0x10` and a fade of 1.0.

## Terrain: LOD and the Bézier manager

`world_draw_patch_list` (`0x22C610`) runs `patch_lod_begin` (`0x22C1A0`), `patch_lod_submit` (`0x22C400`) for each unclipped then clipped patch, the Bézier manager's `vtable +0x2C` unless `GameModule+0x84` → `+0x14`, and `patch_lod_end` (`0x22C3A8`, which flushes the manager, `vtable +0x94`).

**The tessellation, per patch edge.** `patch_lod_begin` takes the camera's position (from the view matrix, `vtable +0x11C`) and the manager's near and far distances (`+0x33C` = 3000 cm, `+0x340` = 15000 cm at start-up, `[gp−0x26D4]`, `[gp−0x26D0]`; setters at vtable `+0x34`, `+0x3C`) and fits a line through (2·near², 3) and (2·far², 1): a = (1 − 3) / (2 far² − 2 near²), b = 3 − a · 2 near². `patch_lod_submit` takes the squared distances d² from the camera to the four corners (`+0x170`, `+0x17C`, `+0x188`, `+0x194`), and for each edge the value b + a · (d²ᵢ + d²ⱼ), clamped to [1, 3] and truncated, indexes the byte table `0x4A2390` = {4, 4, 6, 8}: **4, 6 or 8 vertices along the edge**. Edges in order: corners 0–1, 2–3, 0–2, 1–3. So an edge gets 8 only when both its ends are within about 30 m, 6 out to a root-mean-square distance of about 108 m (√(near² + far²)), 4 beyond. The grids' parameters are built at start-up (`bezier_man_init`, `0x38AA80`): steps of 1/5 (6 × 6) and 1/7 (8 × 8).

**The Bézier manager's lists** (`bezier_man_submit`, vtable `+0xB4`, `0x38ACE0`; `+0xAC`, `0x38AE88`, calls it unless `[gp+0x13FC]` is set, a switch that hides the terrain; `+0x8C`, `0x38ACC8`, empties the lists):

| Edges | List (offset, count) | Per frame | Record |
|---|---|---|---|
| all 4 | `+0x45C`, `+0x458` | 900 | patch, clipped, 0, the patch's u16 `+0x1A6` |
| all 6 | `+0x3CA0`, `+0x3C9C` | 220 | patch, clipped, 1, u16 `+0x1A8` |
| all 8 | `+0x4A64`, `+0x4A60` | 50 | patch, clipped, 2, u16 `+0x1AA` |
| mixed | `+0x4D88`, `+0x4D84` | 75 | 20 bytes: patch, clipped, 2 if any edge is 8 else 0, u16 `+0x1AA`, the four edge counts |

**Patches past a list's limit are not drawn that frame.** The u16 at `+0x1A6`, `+0x1A8`, `+0x1AA` (three of the patch block's "6 × i16 unknown") is a slot in that level's vertex cache (`4x4VifCache`, `6x6VifCache`, `8x8VifCache`, set up by `0x3726B8` with 900, 220 and 140 records); negative means not cached, and the flush builds it (`0x3742E0`, then `0x38C2D8`).

**The flush** (`bezier_man_flush`, `0x38AEC0`, partly read) pushes a render state (layer 2, kind 1, no sort key, ZTST GEQUAL, no alpha test, AREF 20, ALPHA_1 mode 1, ALPHA_2 mode 8: below), then draws the 8 × 8, 6 × 6 and 4 × 4 lists (`bezier_draw_cached_patch`, `0x38C5C0`) and the mixed list under kind 2 (`0x38C970`). It also builds two matrices from the camera's position before drawing: `+0x360` from the sine and cosine of the fractional part of the position × `[0x4A3DD8]` × `[0x4A03AC]` (a scrolling projection), and `+0x3E0` from three rotations by the position × `[0x4A3CDC]`, with `+0x420`–`+0x42C` = 128.0 and `+0x430`–`+0x438` from `0x4A3CE4`; probably the extra passes' texture projections (next paragraph), not read.

**`bezier_draw_cached_patch`** works on a copy of the 432-byte patch (`0x38F258`). The state's textures are the patch's texture `+0x1A0` (first context) and lightmap `+0x1A2` (second context). **The patch's header word 3 (`+0x0C`, "unknown" in [world.md](../formats/world.md) §4) carries material flags in its high half**, read as a material's are (below): bits 19–20 (flags 0x08, 0x10) clamp the first context's texture, bits 21–22 (0x20, 0x40) ask for an extra pass. The DMA calls the patch's cached vertex block (cache base + slot × 0x100) and starts a VU1 routine (`MSCAL`, the address from a per-level table at `0x504240`/`0x5042A0`/`0x504300`, filled at run time by `0x392B98`). Patches with nothing special are queued (`+0x5368`, 16 bytes: texture, lightmap, level, cache address, record) and drawn at the end of the flush grouped by texture pair. Two extra passes go out at once: when the patch's flags have 0x20 or 0x40 (`0x38CCB8`, unless `[gp+0x1400]`; probably the environment map, as on models) and, for 8 × 8 patches that `0x38C558` accepts, `0x38CF98` (unless `[gp+0x1404]`); what they draw is not read.

### Terrain lighting: how the lightmap combines (resolves the terrain-lighting deviation, pending a check)

The kind-1 VU1 program (`0x42E1B4`) draws a patch **twice from one transformed vertex buffer**: routine 310 (pairs 310–358) emits the strips with the GIF tag in VU qword 7 (PRIM 0x5C: triangle strip, Gouraud, textured, blended, **context 1**; registers ST, RGBAQ, XYZF2) and every vertex colour the constant in qword 6, (0x80, 0x80, 0x80, 0x80); routine 390 then rewrites only the ST of the same packets with the lightmap coordinates (routine 861: the second UV set × Q) and kicks them again with the tag in qword 8 (the same primitive in **context 2**). Entries 214, 223, 232 (one per grid size) run both; 193, 200, 207 run only the first; 268 and 275 run the light set-up (routine 27) and lit variants. The static block that comes with the program (`0x44AC80`, 11 qwords to VU address 6) holds the colour and the four tags.

Context 1 has the patch's texture, context 2 its lightmap (clamped both ways: state word 0 bits 4–5 = 3). Every texture is MODULATE with RGBA (`tex_register` `0x366F08` builds TEX0 with TFX 0, TCC 1), so with the vertex colour at 0x80 the first pass writes the texture as it is (ALPHA_1 mode 1: Cs), and the second blends with **ALPHA_2 mode 8: (Cd − Cs) × As**, Cs the lightmap's RGB and As its alpha (0x80 = 1.0):

**pixel = clamp((T − L.rgb) × L.a / 128, 0, 255)**, per channel, T the terrain texture and L the lightmap, in 8-bit units.

This fits the data's channels ([world.md](../formats/world.md) §10): R and G are high in shadow and A is low there (a sampled lightmap: (179, 144, 0, 50) beside (107, 85, 0, 80)), so shadows lose red and green more than blue and turn blue; where R is 0, A up to 151 brightens a little past the texture (the "sunlit snow just above 1.0"); B, at most 30, takes a little blue out. The port's `0.5·R + sky·A` is a fit to this. Open: which VU entry each patch uses (the `MSCAL` tables are filled at run time); lit patches (entries 268, 275) multiply both passes by their vertex light colour. A PCSX2 comparison of one patch would settle both.

The program's routine at pairs 101–190 is **point and spot lighting at the grid vertices**: up to three lights in structure-of-arrays form (positions VU 23–25, spot axes 26–28, then spot falloff, attenuation and colours to 38): per light the direction and distance to the vertex, a spot term a + b·cos + c·cos² (from the cosine with the spot axis, ≥ 0), an attenuation k₂/d² + k₁/d + k₀, the normal's cosine (≥ 0), and colour = ambient + Σ colourᵢ × those three, clamped to 255. The same model is in the kind-3 program (models). Who fills those constants is not read: not `LightMan` (below).

## Models

**`gfx_draw_model`** (`0x37DD78`, 8,520 bytes, partly read; `vtable +0x2FC`; arguments the fade, the instance, its material table, its matrix, and draw flags):
- Nothing when `[gp+0x1418]` is set (a switch that hides models) or the fade is 0.
- Without draw flag 0x400 it culls the instance's box itself (`vtable +0x2EC` against `gfx+0x58A0`, then `+0x5800`), setting 0x20 (clip) when it crosses. The world's lists always pass 0x400.
- Instance flag 0x4000: draw flag 1 and `0x2F4E70` (an object's pose); the meshes' data base is then the model's (`model +0x24`), **otherwise the instance's own `+0x98`**: on disc that word is 0xA0, the offset of the instance's tail, turned into a pointer at load. So each world instance draws its meshes through its own DMA chains: per mesh a `ref` to the model's geometry and a `ref` to the instance's colour packet, an `UNPACK V4-5` (RGBA 5551, one per vertex, expanded to 8 bits a channel) to VU address 0x26 of the batch. The first instance of location 1 has 0xA4A4 for its four vertices: (32, 40, 72, 128). **These are the per-instance vertex colours** ([world.md](../formats/world.md) §8, "the tail"). How the kind-3 program uses them (straight as the GS colour, or with its lights) is not read.
- The scale is the instance's `+0x84` × the model's `+0x18`–`+0x20`; instance `+0x92` bit 0 applies `vtable +0x2F4` (`0x369D88`: multiplies the matrix by another, when `gfx+0xA4`) to the matrix.
- Model flags `+0x10`: 2 turns the model about to face the camera (from its box's centre) and makes an environment-map matrix (draw flag 0x100); 8 pushes a state with Z writes off (word 1 bit 22) on layer 7.
- Per mesh (the model's object table, `+0x04` objects, `+0x08` their records; each mesh 8 bytes: material index, flags, chain offset) it builds a VU header (`model_vu_header`, `0x37DC60`: a DMA `cnt` with `UNPACK` of the 4 × 4 matrix and a word of draw flags, then the environment matrix and the pose when set) and a draw record (below) per pass, and the DMA `call`s the mesh's chain. Render kind 3.
- With a fade other than 1.0 each mesh is drawn twice: once with ALPHA_1 mode 3 (writes nothing: a Z pre-pass) and once with mode 11, (Cs − Cd) × FIX + Cd, FIX = fade × 128, sorted.

**Material state** (the material's word at `+0x0C`, its flags in the high half; mesh flag 8 adds 0x04; `[gp+0x141C]` clears 0x20 and 0x40):

| Material flags | Bucket | ALPHA_1 | ALPHA_2 | Alpha test |
|---|---|---|---|---|
| none (opaque) | opaque | 1: Cs | 3: Cd (second pass writes nothing) | none, AREF 20 |
| 0x02 | alpha-tested | 5: (Cs − Cd)·As + Cd | 3 | GREATER than 92 |
| 0x04, 0x06 | sorted by depth | 5 | 3 | GREATER than 20 |
| 0x20 | opaque | 1 | 2: Cs + Cd (the environment map added) | none |
| 0x22, 0x26 | sorted | 5 | 2 | GREATER than 20 |
| 0x60 | opaque | 1 | 17: Cs × Ad + Cd (the map weighted by the frame's alpha) | none |
| 0x62, 0x66 | sorted | 5 | 17 | GREATER than 20 |
| others with 0x40 | sorted | 5 | 3 | GREATER than 20 |

All with ZTST GEQUAL. So **0x20 is an additive environment map**, and **0x40 masks it by the alpha the first pass left in the frame buffer** (the texture's alpha as a reflection mask: the groomers' bodies, [world.md](../formats/world.md) §8). **Flags 0x08 and 0x10 are the texture's clamp** (0x10 clamps T, 0x08 S, 0x18 both: state word 0 bits 2–3), not a glow. Sorted meshes get a depth key: the object's position through `gfx+0x58A0`, × `gfx+0x5920`, clamped, into word 2 bits 10–28. With draw flag 0x800 and no clamp, opaque, alpha-tested and environment meshes use prebuilt states (draw list `+0x57488`, `+0x57490`, `+0x5748C`).

**Rider models** (character models) load through `charmodel_fixup` (`0x386240`, `vtable +0x36C`): material names starting `alph` or `ea` set bit 0x8000 (alpha), `env0`–`env9` pick an environment map.

**Lights.** `LightMan` (`lightman_add_lights`, `0x38D7C0`, its vtable `+0x2C`) walks 0x70-byte light records (`+0x10` type: 0 directional, 1 spot, 2 point, 3 ambient; `+0x14` intensity; `+0x20`–`+0x28` colour; `+0x2C` direction; `+0x38` position; `+0x5C` the spot's angle, through `0x31BBF0` and `[gp−0x26B8]`; `+0x64`, `+0x65` bytes) and hands each to a setter, `0x38D7A0` (ambient), `0x38D7A8` (directional), `0x38D7B0` (point), `0x38D7B8` (spot). **All four setters are empty (`jr ra`) in this build**, as are the wrappers' targets (`0x38DA38`–`0x38DB58`), so these records light nothing through it. The world's kind-6 "lighting" blocks are probably these records (not checked).

**`irr.dat`** (`DATA/WORLDS/IRR.DAT`, `irradiance_load` `0x38A820`, from the GameModule's load `0x22EBB8` and the front end `0x1A1EF8`): u32 count (45), then 45 eight-byte names, then 45 records of 0xA0 bytes: **nine RGB spherical-harmonic coefficients** (order 2, one per qword, w 0) and a tenth RGB. The names are lighting sets (`BPBR1`, `BPDK1`, `BPTN1`, `APBR1`, … `EPBR2`, `TRANSP`, `eraDYN`, `btopDK1`) and the front end's (`fe_dir`, `fe_map` and the riders' names: `kaori`, `viggo`, `elise`, `nate`, `allegra`, `moby`, `psymon`, `mac`, `zoe`, `griff`). An irradiance environment for lighting the riders by their normals, presumably picked by the course's set; the lookup is not read.

## Render states and the GS

A **render state** is 20 bytes (copied on the stack `gfx+0xE84`, sent by `renderer_set_state` `0x3636E8` when a draw record's state differs from the last):

| Bits | Meaning |
|---|---|
| word 0, 2–3 | CLAMP_1 (`gs_set_clamp` `0x362088`): 0 repeat, 1 clamp T, 2 clamp S, 3 both |
| word 0, 4–5 | CLAMP_2, the same |
| word 0, 6–9 | the **kind**: which VU1 program (1 terrain, 2 mixed-LOD terrain, 3 models, 4 particles, 5, 6, 7; [vu.md](../formats/vu.md)) |
| word 0, 12–19 / 20–27 | FIX for ALPHA_1 / ALPHA_2 |
| word 1, 0–1 | bucket: 0 opaque, 1 alpha-tested, 2 sorted by depth |
| word 1, 2–6 / 7–11 | the ALPHA_1 / ALPHA_2 mode (`gs_set_alpha` `0x361F40`, below) |
| word 1, 12–19 | AREF |
| word 1, 20–21 | ATST: 2 LEQUAL, 3 GREATER, else ALWAYS (`gs_set_test` `0x3621A0`; ZTE on, AFAIL FB_ONLY) |
| word 1, 22 | Z writes off (`gs_set_zbuf` `0x362128`, both contexts) |
| word 1, 23–24 | ZTST: 0 GREATER, 1 GEQUAL, else ALWAYS |
| word 2, 0–4 | a scissor rectangle (a table in the draw list) |
| word 2, 5–9 | the **layer** |
| word 2, 10–28 | the depth key (sorted bucket) |
| word 3, 0–29 | which VU constants to send (`0x364798`) |
| `+0x10`, `+0x12` | the first and second textures (i16, −1 none) |

**ALPHA modes** (`gs_set_alpha`'s table `0x491920`; GS fields A, B, C, D of (A − B)·C + D): 0 → 0; 1 Cs; 2 Cs + Cd (FIX 0x80); 3 Cd; 4 Cd·As; 5 (Cs − Cd)·As + Cd; 6 Cd·(1 − As); 7 Cs·As + Cd; 8 (Cd − Cs)·As; 9 Cd − Cs·As; 10 and 21 Cd·As + Cd; 11 (Cs − Cd)·FIX + Cd; 12 Cs·FIX + Cd; 13, 14 Cs·As; 16 Cs·Ad; 17 Cs·Ad + Cd; 15, 18–20 leave the register unwritten. (The particles' blends 0, 1, 2 map to 2, 5, 9 through `0x44B020`: [scripts.md](scripts.md).)

**Draw records** (0x80 bytes, at most 2,600 a frame in the draw list): the state, the packet address, a scissor index, a pass number. They are hashed by state and texture pair (`0x394A20`, `0x394B50`) and sorted by a key (`render_sort_key`, `0x363D08`), drawn ascending as the inverse of: (31 − layer) << 26 | the bucket's value (opaque 0x3FF, tested 0x3FE, sorted the depth key) << 16 | the kind's rank (4/8 → 1, 6/7 → 2, 3 → 3, 1 → 4, 2 → 5, 5 → 6) << 13 | the texture (and the second texture's low 4 bits) << 3. So: **by layer first, then opaque before alpha-tested before sorted-by-depth**, then by kind and texture. `renderer_build_lists` (`0x362F58`) sends the records in three layer groups (below 6, 6–8, 9 and up): after the first it runs `0x36A6C8` for each view (probably the projected shadows: `shadow_submit` hands them over through `vtable +0x21C`, `0x37D298`), after the last `0x36C2D0` and `0x38FFF0` for each view (not read). For each record it binds the texture pair (`tex_bind_pair` `0x368128`: GS memory allocated on demand, 8-bit textures (`type` 9) in the second pool, `tex_emit_gs_regs` `0x368438`: TEX0_1/2, TEX1, MIPTBP1/2), then `call`s the record's packet.

**Textures** (`tex_register`, `0x366F08`): the type sets the pixel format: 2 → PSMCT16, 8 → PSMCT24, 9 and 10 → PSMT8 (stored as PSMT8H when resident), 11 and 12 → PSMT4, others PSMCT32 (the lightmaps); TEX0's TCC is 1, TFX 0 (MODULATE), CLD 1 for palettes; TEX1 with LCM 1 for a single level, else 5 levels and a K of −0xB9 (fixed point), MIPTBP for the mip levels.

**GIF tags seen:** terrain (kind 1) and models (kind 3) both use PRIM 0x5C (strip) and 0x5D (fan) with ABE and TME and **FGE off**, in context 1 or 2 (CTXT, 0x25C/0x25D). No GS fog was seen in these paths; fog is not found yet.

## Open questions

- Which VU1 entry each patch uses (with or without the lightmap pass, lit or not): the `MSCAL` tables `0x504240`–`0x504300` (filled by `0x392B98`). A PCSX2 GS dump of one patch would confirm the lightmap formula.
- How the kind-3 program uses the instance's vertex colours; what fills the light constants (VU 23–38) of the kind-1 and kind-3 programs, given that `LightMan` stores nothing.
- What writes the World table's states 6 and 3 (the streaming), and what clears flag 2 on emitter instances.
- The terrain's extra passes (`0x38CCB8`, `0x38CF98`) and the two camera-driven matrices (`+0x360`, `+0x3E0`): probably a sparkle or a cloud shadow.
- Fog, the sky, the shadows' pass (`0x36A6C8`), the frame clear (`0x382630`), and where the occluders come from.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x22AFF8` | — | skim | The GameModule's draw (not a Ghidra function): camera set-up, `world_draw_view_cull`, the lists' draws (above). |
| `0x22ADC8` | `world_draw_view_cull` | read | Copies the view, picks occluders, loads VU0, walks the octree, sorts the nodes' contents into lists. |
| `0x22A820` | `world_octree_cull` | read | One octree cell: frustum box test, occluder sphere tests, inside/crossing lists, recursion to level 11. |
| `0x229F20` | `vu0_load_clip_matrices` | read | The view and guard-band clip matrices into VU0 qwords 64–71. |
| `0x229F78` | — | skim | One occluder's five planes into VU0 memory. |
| `0x242498` | `occluder_select` | read | The nearest two occluders facing the camera; their volumes into VU0 (`0x242888` not read). |
| `0x22A590` | `world_take_instances_inside` | read | Instances of inside cells: flag and streaming test, occluder test, unclipped list. |
| `0x22A688` | `world_take_patches_inside` | read | The same for patches. |
| `0x22A760` | `world_take_objects_inside` | read | Type-7 objects (occluder test) and type-8 objects (none). |
| `0x22A358` | `world_draw_instance_lists` | read | Crossing cells' instances through `0x229FB8`, then the pending one. (Name from [scripts.md](scripts.md); it fills lists rather than drawing.) |
| `0x22A3F8` | `world_cull_patch_lists` | read | Crossing cells' patches through `world_patch_cull`. |
| `0x22A498` | `world_cull_object_lists` | read | Crossing cells' type-7 objects through `world_object7_cull`; type 8 straight to its list. |
| `0x229FB8` | — | read | The instance draw test (above): flags 1 and 2, streaming states, VU0 box test, filed by result. |
| `0x22A118` | `world_patch_cull` | read | The patch test: streaming (negative `+0x156` fails), VU0 box test, filed by result. |
| `0x22A260` | `world_object7_cull` | read | The type-7 object test: VU0 box test only. |
| `0x22C068` | `world_draw_instance_list` | read | State set-up; each instance to `gfx_draw_instance` with flags 0xC00/0x400, \|0x20 when clipped. |
| `0x22C6F8` | `world_draw_object7_list` | skim | Both type-7 lists to `GameModule+0x18`'s vtable `+0x14` (0, 2), then `0x2DBCC0`. |
| `0x22C780` | `world_draw_object8_list` | skim | Type-8 lists to `GameModule+0x1C` (`0x2E2CC0`, `0x2E2D20`, `0x2E2DF8`). |
| `0x22C610` | `world_draw_patch_list` | read | LOD begin, each patch submitted, the manager's `+0x2C`, LOD end. |
| `0x22C1A0` | `patch_lod_begin` | read | Camera position, the line through (2 near², 3) and (2 far², 1), the manager's `+0x8C`. |
| `0x22C400` | `patch_lod_submit` | read | Per-edge vertex counts from the corners' squared distances (table `0x4A2390`); to the manager's `+0xAC`. |
| `0x22C3A8` | `patch_lod_end` | read | The manager's flush (`+0x94`). |
| `0x375548` | `gfx_new` | read | Allocates the graphics manager (0x75E0, `PS2GraphicsMan`), constructs it. |
| `0x394DD8` | `gfx_construct` | read | Base constructor `0x368CC0`, vtable `0x492BD0`. |
| `0x375580` | `gfx_init` | read | VU0 microcode, DMA and VIF reset, packet buffers (0x199940 and 0x4CC40 bytes), a semaphore pair, the render thread (`0x382280`) and the GS and VIF1 interrupt handlers (`0x382100`, `0x382190`), video modes, the draw list (`0x3948A0`, `0x362480`), the texture manager (`0x366AB0`), the default state (`0x500E20`), the background black, constants at `0x504130`–`0x507DCC` (not followed). |
| `0x388BE8` | — | read | `vtable +0x7C`: the background colour (RGB floats × 255) into `+0x6AE0`. |
| `0x382630` | — | skim | The frame's clear: sprites in the background colour (reads `+0x6AE0`). |
| `0x37D4A8` | — | skim | Opens the frame's packet when `+0x6B90` is 0 (35 callers). |
| `0x37D9C8` | — | skim | `vtable +0x2EC`: a box against a clip matrix: 0 inside, 1 outside, 2 crossing (from its callers). |
| `0x369778` | `gfx_draw_instance` | read | `vtable +0x304`: `gfx_draw_model` with fade 1.0, the instance's materials `+0x94` and matrix `+0x10`. |
| `0x37DD78` | `gfx_draw_model` | read | Partly: the cull, the data base (instance tail or model), scale, model flags, the material states, the passes and records (above); the matrix maths not followed. |
| `0x37DC60` | `model_vu_header` | read | A mesh's VU header: matrix and draw flags; environment matrix (`0x37DB80`), pose (`0x37DBD8`). |
| `0x369D88` | — | skim | `vtable +0x2F4`: multiplies a matrix by another (`0x38EDF8`) when `+0xA4` is set. |
| `0x3636E8` | `renderer_set_state` | read | The state word to GS registers (table above) and the VU program and constants by kind. |
| `0x364798` | — | read | By kind (table `0x4919B0`): kind 1 calls the program's DMA (`0x42E190`), its static block (`0x44AC80`) and 6 qwords of the view's constants (draw list `+0x69CD0 + 0x180·view`, `+0x80`); kind 3 the program `0x4357D0` and block `0x44AD40`; others not read. |
| `0x361F40` | `gs_set_alpha` | read | ALPHA_1/2 from a mode (table above). |
| `0x362088` | `gs_set_clamp` | read | CLAMP_1/2: repeat, clamp T, clamp S, both. |
| `0x3621A0` | `gs_set_test` | read | TEST_1/2: alpha test, AREF, AFAIL FB_ONLY, Z test. |
| `0x362128` | `gs_set_zbuf` | read | ZBUF_1/2 with the Z-write mask. |
| `0x362F58` | `renderer_build_lists` | read | Records in three layer groups, textures bound, packets called; shadows (`0x36A6C8`) after the first group, `0x36C2D0`/`0x38FFF0` after the last. |
| `0x363D08` | `render_sort_key` | read | The draw order key (above). |
| `0x394A20`, `0x394B50` | — | skim | The state-and-texture-pair hash: find or add a record list. |
| `0x368128` | `tex_bind_pair` | read | Makes both textures resident (GS memory, `0x3667A8`), uploads (`0x367C38`, `0x367FB8`), registers. |
| `0x368438` | `tex_emit_gs_regs` | read | TEX0, TEX1, MIPTBP for one context from the texture's record. |
| `0x366F08` | `tex_register` | read | A texture's record: format by type, sizes, TEX0/TEX1/MIPTBP templates (above). |
| `0x366958` | — | skim | `TempTex`: a temporary texture copy for 8-bit textures too big for the pool. |
| `0x366C18`, `0x366D28` | — | skim | `NBTexInfo`, `BTexInfo`: allocate a texture record (new, or at a given slot). |
| `0x3667A8` | — | skim | Allocates GS memory in a pool (6 callers). |
| `0x38AA48` | `bezier_man_new` | read | Allocates the Bézier manager (`PS2BezierMan`, 0x9C90). |
| `0x38A9B0` | `bezier_man_construct` | read | Base `0x3747D0`, vtable `0x4930D0`, the caches' object (`0x372670`), init. |
| `0x38AA80` | `bezier_man_init` | read | The three vertex caches (`0x3726B8`: 900, 220, 140), buffers, near 3000 and far 15000, the 6 × 6 and 8 × 8 parameter grids. |
| `0x3726B8` | — | skim | `4x4CacheRecord`, `6x6CacheRecord`, `8x8CacheRecord`: the caches' records. |
| `0x38ACC8` | — | read | `+0x8C`: empties the four lists (not a Ghidra function). |
| `0x38ACE0` | — | read | `+0xB4`, the submit: the patch to its level's list, or the mixed list (above). |
| `0x38AE88` | `bezier_man_draw_patch` | read | `+0xAC`: submit unless `[gp+0x13FC]`. |
| `0x3946C8`–`0x394764` | — | read | The manager's accessors: near and far get and set (`+0x33C`, `+0x340`), flags `+0x344`, `+0x34C`, `+0x350`, `+0x354`. |
| `0x38AEC0` | `bezier_man_flush` | read | Partly: the state, the camera-driven matrices, the cache builds, the lists drawn in order, the queued pairs; the matrices' use not followed. |
| `0x38C5C0` | `bezier_draw_cached_patch` | read | One cached patch: state, DMA call, `MSCAL`; queued or drawn with its extra passes. |
| `0x38C970` | — | skim | A mixed-LOD patch (kind 2). |
| `0x3742E0` | — | skim | Builds a patch's vertex cache block (4 callers). |
| `0x38CCB8`, `0x38CF98` | — | skim | The terrain's two extra passes (above). |
| `0x38C2D8`, `0x38C558` | — | skim | After a cache build; whether an 8 × 8 patch gets the second extra pass. |
| `0x38D4B8` | — | skim | The flush's end (packet close). |
| `0x37A080` | — | skim | `vtable +0x264`: a `cPS2GridMesh` (0x1CC bytes, `0x384C88`, `GridMeshMem`). |
| `0x38D720` | `lightman_new` | read | The light manager (0x14 bytes); its base (`0x38A960`) stores it at `[gp+0x2B1C]`. |
| `0x38A978` | — | read | The light manager's destructor. |
| `0x38D7C0` | `lightman_add_lights` | read | Light records to the setters by type (above). |
| `0x38D7A0`, `0x38D7A8`, `0x38D7B0`, `0x38D7B8` | — | read | The ambient, directional, point and spot setters: empty. |
| `0x38DA38`, `0x38DA88`, `0x38DAE8`, `0x38DB58` | — | read | Wrappers: a light instance (vtable `+0x14`), then the empty setter. |
| `0x38A820` | `irradiance_load` | read | `data/worlds/irr.dat`: names and spherical-harmonic records (`IrradianceNames`, `IrradianceArray`). |
| `0x386240` | `charmodel_fixup` | skim | `vtable +0x36C`: a rider model's pointers fixed up; material names `alph`, `ea`, `envN`; matrix history (`0x3693A8`, `BlendedMatrixHistory`). |
| `0x38DBF8` | — | skim | A matrix-times-vector helper (16 callers). |
| `0x38EFB0`, `0x38F1B8` | — | skim | A stack allocator for packet memory (`[0x4A3E0C]`; 30 and 26 callers). |
| `0x391800`, `0x391B00`, `0x391980`, `0x391D40`, `0x392458` | — | skim | Fonts: drawing and measuring strings (glyphs 12 bytes; `0x391B00` 60 callers). |
| `0x391258`, `0x3912D8`, `0x391598` | — | skim | Font loading (`font:%24s`, `Glyphs`, `FontTemp`, `FontPalTemp`). |
| `0x382280` | — | skim | The render thread (started by `gfx_init`). |
