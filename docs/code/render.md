# The renderer: draw lists, culling, terrain and model drawing, render states

From the GameModule's draw down to the GS registers (PLAN.md Phase A, first pass, 2026-10-06). Area `render` and `render-world` (`0x364000`–`0x394000`), plus the world's draw-list code next to the GameModule (`0x229E10`–`0x22C820`) and the render-state code just below the area (`0x361F40`–`0x363D08`), which decide what is drawn. Read: what is culled, the terrain's LOD and its two passes, the model draw's material states, the render-state word and the draw order. Not read yet: most of the graphics manager's methods, the VU1 programs past the parts quoted, fog, the sky, the font and UI drawing.

**Second pass** (2026-10-06, the rest of `0x3618F8`–`0x396C88`): which VU1 entry draws what (the tables are constants, and models get theirs at load), how models use their vertex colours and lights, the characters' skinning and lighting (a quadratic spherical-harmonic light set), the terrain's extra passes (environment map, projected shadows, sparkles), the full-screen passes (depth fog, light glow, screen tint), the sky, the frame's order and the render thread, the 2D drawing. The rest of the area is skimmed by family (*Functions*, second table).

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
| `+0x10B0` | the environment-map textures by index (characters' `envN` materials; `+0x10A8` the terrain's default) |
| `+0x10DC`, `+0x6D20` | the view stack: depth, then 0x230-byte saved views (vtable `+0xAC` pushes, `+0xB4` pops) |
| `+0x13E8` | the bone palette (0x40 bytes a bone) the characters are drawn with |
| `+0x13EC`, `+0x13F0` | the projected shadows this frame: count, then 0xA0-byte records (below, *Terrain: the extra passes*) |
| `+0x5780`–`+0x5920` | the current view's matrices: `+0x5800` guard-band clip, `+0x58A0` view clip, `+0x58E0`/`+0x58F0` screen scale and offset, `+0x5900` the viewport (four u16), `+0x5920` the depth-key scale |
| `+0x5930` + 0x40·v, `+0x59B0` + 8·v | each view's projection and rectangle (vtable `+0x3A4`, `0x3861D8`, adds a view) |
| `+0x5A00`, `+0x5A14` | the VIF1 and GIF packets being built (double-buffered: 0xCCC80 and 0x26600 bytes) |
| `+0x5A80`, `+0x5A84` | the Z buffer's and the frame buffer's base in GS memory (pages) |
| `+0x5A8C` | the render thread's state (below, *The frame*); `+0x5AB8` the vertical blanks a frame waits for |
| `+0x6B94` | the screen window: a mode and four floats (vtable `+0x144` the mode, `+0x14C` all five) |
| `+0x6BB0` | the characters' light set (ten qwords) |
| `+0x6C64` + 0x20·v, `+0x6CA4` + 0x18·v, `+0x6CD4` + 0x1C·v | each view's depth fog, screen tint and light glow settings (below, *Full-screen passes*) |
| `+0x6D0C`, `+0x6D10` | the after-frame callback and its argument (vtable `+0x3AC`; the lens effects' depth read-back) |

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

**The flush** (`bezier_man_flush`, `0x38AEC0`, partly read) pushes a render state (layer 2, kind 1, no sort key, ZTST GEQUAL, no alpha test, AREF 20, ALPHA_1 mode 1, ALPHA_2 mode 8: below), then draws the 8 × 8, 6 × 6 and 4 × 4 lists (`bezier_draw_cached_patch`, `0x38C5C0`) and the mixed list under kind 2 (`0x38C970`). It also builds two matrices from the camera's position before drawing: `+0x360`, **the environment pass's matrix** (below; read 2026-10-08 in the disassembly, `0x38AF88`–`0x38B2E0`, VU0 macro code): the camera's world-to-view matrix (vtable call), its 3 × 3 transposed, the eye = −t · Rᵀ (t its translation row); two angles, α = eye.y × `[gp+0x1368]` and β = eye.x × it (−0.0005 rad per cm, `0x4A3DD8`, only read), each kept to (−2π, 2π) through 1/2π and 2π (`0x4A03AC`, `0x4A03B0`; the fraction by truncation, the EE's `cvt.w.s`), `math_sincos` of each ((sin, cos)); then M = RotY · RotX · `0x5043C0` in row vectors (each product row j of the left matrix times the right one: `vmula`/`vmadda` by the left's x, y, z, w), with RotY rows (sin β, 0, −cos β, 0), (0, 1, 0, 0), (cos β, 0, sin β, 0), RotX rows (1, 0, 0, 0), (0, sin α, cos α, 0), (0, −cos α, sin α, 0), both last rows (0, 0, 0, 1), and the clip-to-texture matrix (`render_static_init` `0x393968`–`0x3939C4`) rows (½, 0, 0, 0), (0, −½, 0, 0), (0, 0, 0, 0), (½, ½, 1, 1). The view's rotation is not in it (the first pass said it was): only the eye's position turns it; and `+0x3E0` from three rotations by the camera's position × `[gp+0x126C]` (the Detail System's "Sparkle Spin Scale", −0.0045), with `+0x420`–`+0x42C` = 128.0 and `+0x430`–`+0x438` from the sparkle sizes `[gp+0x1274]`–`[gp+0x127C]` (10, 0, 3): **the sparkles'** (below).

**`bezier_draw_cached_patch`** works on a copy of the 432-byte patch (`0x38F258`). The state's textures are the patch's texture `+0x1A0` (first context) and lightmap `+0x1A2` (second context). **The patch's header word 3 (`+0x0C`, "unknown" in [world.md](../formats/world.md) §4) carries material flags in its high half**, read as a material's are (below): bits 19–20 (flags 0x08, 0x10) clamp the first context's texture, bits 21–22 (0x20, 0x40) ask for an extra pass. The DMA calls the patch's cached vertex block (cache base + slot × 0x100) and starts a VU1 routine (`MSCAL`, entry 2 + the record's clipped flag of the patch's level table, `0x504240`/`0x5042A0`/`0x504300`: constants, below, *Which VU1 entry draws what*). Patches with nothing special are queued (`+0x5368`, 16 bytes: texture, lightmap, level, cache address, record) and drawn at the end of the flush grouped by texture pair (the same entries). Two extra passes go out at once: when the patch's flags have 0x20 or 0x40, the environment pass (`bezier_draw_env_pass` `0x38CCB8`, unless `[gp+0x1400]`) and, for 8 × 8 patches touched by a projected shadow (`bezier_patch_shadow_mask` `0x38C558`), the shadow pass (`bezier_draw_shadow_pass` `0x38CF98`, unless `[gp+0x1404]`): below, *Terrain: the extra passes*.

### Terrain lighting: how the lightmap combines (ported: `ssx3-game` `gs.rs`, `TerrainMaterial`)

The kind-1 VU1 program (`0x42E1B4`) draws a patch **twice from one transformed vertex buffer**: routine 310 (pairs 310–358) emits the strips with the GIF tag in VU qword 7 (PRIM 0x5C: triangle strip, Gouraud, textured, blended, **context 1**; registers ST, RGBAQ, XYZF2) and every vertex colour the constant in qword 6, (0x80, 0x80, 0x80, 0x80); routine 390 then rewrites only the ST of the same packets with the lightmap coordinates (routine 861: the second UV set × Q) and kicks them again with the tag in qword 8 (the same primitive in **context 2**). Entries 215, 224, 233 (one per grid size) run both; 194, 201, 208 run only the first; 269 and 276 run the light set-up (routine 27) and lit variants. (Corrected in the second pass: the first pass gave 214, 223, 232, 193, 200, 207, 268, 275, which are the `D`-flagged pairs just before each entry.) The static block that comes with the program (`0x44AC80`, 11 qwords to VU address 6) holds the colour and the four tags.

Context 1 has the patch's texture, context 2 its lightmap (clamped both ways: state word 0 bits 4–5 = 3). Every texture is MODULATE with RGBA (`tex_register` `0x366F08` builds TEX0 with TFX 0, TCC 1), so with the vertex colour at 0x80 the first pass writes the texture as it is (ALPHA_1 mode 1: Cs), and the second blends with **ALPHA_2 mode 8: (Cd − Cs) × As**, Cs the lightmap's RGB and As its alpha (0x80 = 1.0):

**pixel = clamp((T − L.rgb) × L.a / 128, 0, 255)**, per channel, T the terrain texture and L the lightmap, in 8-bit units.

This fits the data's channels ([world.md](../formats/world.md) §10): R and G are high in shadow and A is low there (a sampled lightmap: (179, 144, 0, 50) beside (107, 85, 0, 80)), so shadows lose red and green more than blue and turn blue; where R is 0, A up to 151 brightens a little past the texture (the "sunlit snow just above 1.0"); B, at most 30, takes a little blue out. (The port's earlier `0.5·R + sky·A` was a fit to this.) **Every terrain patch takes both passes**: the cached and queued draws always use entry 2 or 3 (texture, then lightmap; 3 the clipped variant of the lightmap pass), and mixed-LOD patches the kind-2 program's equivalents; the unlit-only and lit entries are not used by these paths (second pass, below). A PCSX2 comparison of one patch would still confirm the formula.

Checked for the port (2026-10-08): ALPHA_2 mode 8 is the value 0x81 (`gs_set_alpha`'s case at `0x361FC8`: A = Cd, B = Cs, C = As, D = 0) and mode 1 is 0x2A (D = Cs alone). The frame's draw environment (`0x382630`, the GIF packet built from `0x382F50` on) sets **COLCLAMP 1** (a negative T − L clamps to 0 rather than wrapping), PRMODECONT 1, TEXA (0x80, 0x80), PABE 0, FBA 0 in both contexts, and DTHE and DIMX from `gfx+0x59E0` and `+0x59D0`. Textures filter bilinearly (`tex_register`'s TEX1: MMAG 1, MMIN 1 for one level, 5 with mipmaps). The flush's state has no alpha test and ALPHA_1 mode 1, so **terrain is solid whatever its texture's alpha**, texture 307 (the one cut-out, [world.md](../formats/world.md) §5) included. The port draws each (texture, lightmap, clamp) group with both passes in one shader, the lightmap sampled per pixel as the GS does.

The program's routine at pairs 101–190 is **point and spot lighting at the grid vertices**: up to three lights in structure-of-arrays form (positions VU 23–25, spot axes 26–28, then spot falloff, attenuation and colours to 38): per light the direction and distance to the vertex, a spot term a + b·cos + c·cos² (from the cosine with the spot axis, ≥ 0), an attenuation k₂/d² + k₁/d + k₀, the normal's cosine (≥ 0), and colour = ambient + Σ colourᵢ × those three, clamped to 255. The same model is in the kind-3 program (pairs 1–278). Who fills those constants is not read: not `LightMan` (below). The terrain's draws never take the lit entries (269, 276), and the models' paths use the quadratic light routine instead (below, *Models: the kind-3 program's paths*), so these point and spot routines look unused in this build.

## Models

**`gfx_draw_model`** (`0x37DD78`, 8,520 bytes, partly read; `vtable +0x2FC`; arguments the fade, the instance, its material table, its matrix, and draw flags):
- Nothing when `[gp+0x1418]` is set (a switch that hides models) or the fade is 0.
- Without draw flag 0x400 it culls the instance's box itself (`vtable +0x2EC` against `gfx+0x58A0`, then `+0x5800`), setting 0x20 (clip) when it crosses. The world's lists always pass 0x400.
- Instance flag 0x4000: draw flag 1 (**lit**) and the instance's real-time light set from `0x2F4E70` (`rtl_instance_lights`, [effects.md](effects.md); the first pass called it "an object's pose", corrected); the meshes' data base is then the model's (`model +0x24`), **otherwise the instance's own `+0x98`**: on disc that word is 0xA0, the offset of the instance's tail, turned into a pointer at load. So each world instance draws its meshes through its own DMA chains: per mesh a `ref` to the model's geometry and a `ref` to the instance's colour packet, an `UNPACK V4-5` (RGBA 5551, one per vertex, expanded to 8 bits a channel) to VU address 0x26 of the batch. The first instance of location 1 has 0xA4A4 for its four vertices: (32, 40, 72, 128). **These are the per-instance vertex colours** ([world.md](../formats/world.md) §8, "the tail"). The kind-3 program takes them in place of lighting (below, *Models: the kind-3 program's paths*).
- The scale is the instance's `+0x84` × the model's `+0x18`–`+0x20`; instance `+0x92` bit 0 applies `vtable +0x2F4` (`0x369D88`: multiplies the matrix by another, when `gfx+0xA4`) to the matrix.
- Model flags `+0x10`: 2 turns the model about to face the camera (from its box's centre) and makes an environment-map matrix (draw flag 0x100); 8 pushes a state with Z writes off (word 1 bit 22) on layer 7.
- Per mesh (the model's object table, `+0x04` objects, `+0x08` their records; each mesh 8 bytes: material index, flags, chain offset) it builds a VU header (`model_vu_header`, `0x37DC60`: a DMA `cnt` with `UNPACK` of the 4 × 4 matrix and a word of draw flags to VU 0–4, then a second matrix to VU 5–8 when one is passed (`0x37DB80`), and with draw flag 1 the light set (`model_vu_lightset` `0x37DBD8`: three qwords to VU 9–11, the ten-qword set to VU 15–24); corrected from "the pose") and a draw record (below) per pass, and the DMA `call`s the mesh's chain. Render kind 3.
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

**The alpha test leaves nothing out of the picture.** A pixel failing it is still drawn, blended as the state says, only without its depth write (AFAIL FB_ONLY, `gs_set_test`): the soft edges of trees, fences and the riders' hair, which a later draw behind them still draws over. Under Z writes off (the sky) the test changes nothing. (Ported as two draws of each tested mesh, `ssx3-game`'s `gs.rs`; [deviations](../deviations.md), *Blending*.)

**Rider models** (character models) load through `charmodel_fixup` (`0x386240`, `vtable +0x36C`): material names starting `alph` or `ea` set bit 0x8000 (alpha), `env0`–`env9` pick an environment map.

**Lights.** `LightMan` (`lightman_add_lights`, `0x38D7C0`, its vtable `+0x2C`) walks 0x70-byte light records (`+0x10` type: 0 directional, 1 spot, 2 point, 3 ambient; `+0x14` intensity; `+0x20`–`+0x28` colour; `+0x2C` direction; `+0x38` position; `+0x5C` the spot's angle, through `0x31BBF0` and `[gp−0x26B8]`; `+0x64`, `+0x65` bytes) and hands each to a setter, `0x38D7A0` (ambient), `0x38D7A8` (directional), `0x38D7B0` (point), `0x38D7B8` (spot). **All four setters are empty (`jr ra`) in this build**, as are the wrappers' targets (`0x38DA38`–`0x38DB58`), so these records light nothing through it. The world's kind-6 "lighting" blocks are probably these records (not checked).

**`irr.dat`** (`DATA/WORLDS/IRR.DAT`, `irradiance_load` `0x38A820`, from the GameModule's load `0x22EBB8` and the front end `0x1A1EF8`): u32 count (45), then 45 eight-byte names, then 45 records of 0xA0 bytes: **nine RGB spherical-harmonic coefficients** (order 2, one per qword, w 0) and a tenth RGB. The names are lighting sets (`BPBR1`, `BPDK1`, `BPTN1`, `APBR1`, … `EPBR2`, `TRANSP`, `eraDYN`, `btopDK1`) and the front end's (`fe_dir`, `fe_map` and the riders' names: `kaori`, `viggo`, `elise`, `nate`, `allegra`, `moby`, `psymon`, `mac`, `zoe`, `griff`). An irradiance environment for lighting the riders by their normals. The records are kept in an array at `0x5041F8` (count `+0x04`, records `+0x08`; `irradiance_get` `0x38A748` clamps the index, `0x38A770`/`0x38A7A0` find one by name) and turned into light sets (below, *Light sets*).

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

**The default state** (`0x500E20`, which draws copy and change): zeroed by `render_static_init`, then set by the graphics manager's base constructor (`0x368CC0`, read 2026-10-08): repeated both ways, kind 0, ALPHA_1 and ALPHA_2 mode 5 ((Cs − Cd)·As + Cd) with FIX 0, the opaque bucket, ATST GREATER with AREF 0, Z writes on, ZTST GEQUAL, scissor 0, **layer 4**, depth key 0, no VU constants, no textures. (A draw that only turns Z writes off, as the anger mark, keeps mode 5 and the alpha test.)

**ALPHA modes** (`gs_set_alpha`'s table `0x491920`; GS fields A, B, C, D of (A − B)·C + D): 0 → 0; 1 Cs; 2 Cs + Cd (FIX 0x80); 3 Cd; 4 Cd·As; 5 (Cs − Cd)·As + Cd; 6 Cd·(1 − As); 7 Cs·As + Cd; 8 (Cd − Cs)·As; 9 Cd − Cs·As; 10 and 21 Cd·As + Cd; 11 (Cs − Cd)·FIX + Cd; 12 Cs·FIX + Cd; 13, 14 Cs·As; 16 Cs·Ad; 17 Cs·Ad + Cd; 15, 18–20 leave the register unwritten. (The particles' blends 0, 1, 2 map to 2, 5, 9 through `0x44B020`: [scripts.md](scripts.md).)

**Draw records** (0x80 bytes, at most 2,600 a frame in the draw list): the state, the packet address, a scissor index, a pass number. They are hashed by state and texture pair (`0x394A20`, `0x394B50`) and sorted by a key (`render_sort_key`, `0x363D08`), drawn ascending as the inverse of: (31 − layer) << 26 | the bucket's value (opaque 0x3FF, tested 0x3FE, sorted the depth key) << 16 | the kind's rank (4/8 → 1, 6/7 → 2, 3 → 3, 1 → 4, 2 → 5, 5 → 6) << 13 | the texture (and the second texture's low 4 bits) << 3. So: **by layer first, then opaque before alpha-tested before sorted-by-depth**, then by kind and texture. `renderer_build_lists` (`0x362F58`) sends the records in three layer groups (below 6, 6–8, 9 and up): after the first it runs the **depth fog** for each view (`fog_draw_view`, `0x36A6C8`; the first pass guessed the shadows, corrected), after the second it closes the frame's first DMA part and runs the **light glow** (`glow_draw_view`, `0x36C2D0`) and the **screen tint** (`tint_draw_view`, `0x38FFF0`) for each view, then the third group (below, *The frame*). For each record it binds the texture pair (`tex_bind_pair` `0x368128`: GS memory allocated on demand, 8-bit textures (`type` 9) in the second pool, `tex_emit_gs_regs` `0x368438`: TEX0_1/2, TEX1, MIPTBP1/2), then `call`s the record's packet.

**Textures** (`tex_register`, `0x366F08`): the type sets the pixel format: 2 → PSMCT16, 8 → PSMCT24, 9 and 10 → PSMT8 (stored as PSMT8H when resident), 11 and 12 → PSMT4, others PSMCT32 (the lightmaps); TEX0's TCC is 1, TFX 0 (MODULATE), CLD 1 for palettes; TEX1 with LCM 1 for a single level, else 5 levels and a K of −0xB9 (fixed point), MIPTBP for the mip levels.

**GIF tags seen:** terrain (kind 1) and models (kind 3) both use PRIM 0x5C (strip) and 0x5D (fan) with ABE and TME and **FGE off**, in context 1 or 2 (CTXT, 0x25C/0x25D). No GS fog was seen in these paths, and none is used: the fog is a full-screen pass over the depth buffer (below, *Full-screen passes*).

## Which VU1 entry draws what

**Terrain.** The level tables (pointers at `0x44B5D0`: `0x504240` 4 × 4, `0x5042A0` 6 × 6, `0x504300` 8 × 8, `0x504360` mixed) are constants written by the render module's static initialiser (`render_static_init`, `0x392B98`, run at start-up), not filled at run time. Twelve 8-byte entries each; the first word is an `MSCAL` pair address:

| Entry | 4 × 4 | 6 × 6 | 8 × 8 | Kind-1 routines | Used by |
|---|---|---|---|---|---|
| 0, 1 | 194 | 201 | 208 | transform (0, 9, 18), then 310: the texture pass | nothing seen |
| 2 | 215 | 224 | 233 | + 390: the lightmap pass | every cached or queued patch, unclipped |
| 3 | 242 | 251 | 260 | + 424: the lightmap pass, clipped | the same, clipped |
| 4, 5 | 269 | 276 | (same) | 27 (light set-up) + 474 / 533 | nothing seen |
| 6, 7 | 283 | 290 | (same) | 364 (texture coordinates from a matrix through the position) + 390 / 424 | the shadow pass |
| 8, 9 (10, 11 repeat them) | 297 | 304 | (same) | 377 (no transform: the normals sent at +64 through the matrix at +128, x and y into the second UV set; routine 883) + 390 / 424 on the packets the last draw left | the environment pass |

The mixed table runs the kind-2 program the same way (entries 2 and 3 are its pairs 308 and 327). So the lightmap pass is on every terrain patch.

**Models.** No `MSCAL` sits in a model's data on disc. When a model block is linked at load (`0x3ABB98`, the streaming area's model link), each mesh chain is relocated and the VIF word in the last qword of each packet is set to `MSCAL 1102` (the mesh's first packet) or `MSCAL 1113` (the others) of the kind-3 program; meshes with 0x60000 in their record's first word (or whose address had the scratchpad bit) also get `ref`s to 16-byte VIF snippets at `0x508E00`, `0x508E10`, `0x508E20` spliced in (not read). Both entries test `ITOP`. A batch is two packets: the geometry (`STCYCL`, `STMOD`, `STROW`, **`ITOP 0`**, the header, strip lengths, UVs, positions) and the normals (`UNPACK V3-16` to positions + 2n), whose last qword is `STMASK 0`, the `MSCAL` (written over a `0xDEADBEEF` at load) and **`ITOP 1`**. VIF latches `ITOP` when a program starts, so every batch's own `MSCAL` sees 0 and takes the first path below; the `ITOP 1` after it is for a later `MSCAL` with no new data (second pass, below). **An instance's tail** (corrected 2026-10-08; the first pass had the colours raise `ITOP`): the instance link (`0x3ABDF8`, which also sets the instance's flags `+0x08` to its scripts entry word's high half in both halves, ORed with 2) walks the model's objects and meshes (`0x3ABEA8`) and relocates one chain per mesh from the tail on (`0x3AC058`): per batch a `ref` to the model's geometry packet (relocated by the model's data base) and a `ref` to the instance's colour packet (relocated by the tail) in place of the normals packet, the `MSCAL` written into the colour packet's last qword. The colour packet is `STCYCL 1,1`, **`UNPACK V4-5` to the normals' address** (positions + 2n: the first instance of location 1, a 4-vertex batch, positions at TOPS + 0x1E, UVs + 0x22, colours + 0x26), then `STMASK 0`, `MSCAL`, `ITOP 1`. With bit 31 (the scratchpad flag) on the geometry address the group is longer: with a `ret` as its fourth tag, geometry, colours and a model packet, which the link moves behind a `ref` to the 16-byte snippet at `0x508E00` (writing the ret over the spare qword after it); otherwise six tags, two batches' geometry and colours and two model packets, each with its `MSCAL`. Every one of the 61,282 meshes' chains on the disc has a colour per vertex (`ssx3_formats::world::model::instance_colours`). A mesh's first packet starts its data at TOPS + 27, after the mesh header (VU 0–26).

**2D strips** (`gfx_draw_strip`, below) start the kind-3 program at pair 599 (598, a `D` pair, when the one-shot debug switch `[gp+0x12A8]` is set). **Characters** use kind 6 (below).

### Models: the kind-3 program's paths

| Path | When | What it does |
|---|---|---|
| 1124 / 1131 → 1157, 1192 | `ITOP` 0: every batch's own `MSCAL` | 1157 (first packet) copies the header's matrices up (and with draw flag 1 the light set, 1070); 1192 picks the UV routine by draw flags 0x02, 0x04, 0x08, 0x10 (routine 1000), runs the **light routine 279** when draw flag 1 is set (routine 1054), then the output routine: clipped (0x20) and lit 1516, clipped 1445, lit 1381, else 1313 |
| 1137 / 1144 → 1250 | `ITOP` non-zero: a second `MSCAL` on the same output | the second pass: picks the UV routine by draw flags 0x40, 0x80, 0x100, 0x200 (routine 1026), rewrites only the ST of the output already built (1644; 1516 when clipped), puts VU 31's PRIM into the GIF tag and kicks it again; **never calls the light routine** |

UV routines: 369 copies the UVs; 381 applies a 2 × 2 matrix and an offset (VU 10–13: a scrolling or animated texture); 413 projects the position through a 3 × 2 matrix and an offset; 1664 makes a reflection vector from the normal and the eye vector (the environment map). The clipped output (1516) transforms by the matrix that 1157 builds at VU 6–9 (the mesh's matrix times VU 0–3), writes ST × Q and XYZ and leaves the colour slot of each vertex to the path before it. **The unlit outputs (1313, 1445) copy each vertex's qword at positions + 2n, as it stands, into its colour slot**: the instance's colours, which sit where the normals would; the lit ones (1381, 1516) take the light routine's results instead.

**The light routine (279)** evaluates a quadratic in the vertex normal: the normal n (V3-16 / 32768) is turned by the 3 × 3 at VU 25–27 (n' = n.x VU25 + n.y VU26 + n.z VU27), then each channel = c₀ + c₁x² + c₂y² + c₃z² + c₄xy + c₅zx + c₆yz + c₇x + c₈y + c₉z (the ten qwords at VU 15–24; the cross terms from `OPMULA`, which gives (yz, zx, xy) in x, y, z, the first pass had c₄ and c₆ swapped), clamped to 0–255 and truncated (`FTOI0`): the polynomial form of an order-2 spherical-harmonic irradiance (below, *Light sets*). Routine 1070 copies the set and the 3 × 3 up from the header (TOPS + 15–24 and + 9–11, sent by `model_vu_lightset`) and scales the colours by 128, so 1.0 becomes the GS's 0x80; the alpha is c₀'s w set to 128, the others' 0.

So: **world instances are drawn with their tails' colours and no lighting**; instances with flag 0x4000 (draw flag 1) are drawn from the model's own data and lit per vertex by their real-time light set. Which those are comes from their scripts entries: 336 instances in the world, the crash bags, the cable cars (`tramlores`), sleds, the avalanche balls, a few billboards and rice bags (16 on location 8, entry flags 0x4021). The colours are RGBA 5551 expanded by the `UNPACK` (a 5-bit channel × 8, so up to 248: under MODULATE that is up to 1.94 × the texture; the 1-bit alpha × 0x80, so a colour without it, 21,949 of 4.1 million, leaves alpha 0). The port draws both from here (`ssx3-game` `gs.rs`, `ModelMaterial`).

## Characters (riders)

`gfx_draw_character` (`0x37A150`, vtable `+0x31C`, from the model draw `0x310368` that `rider_draw` calls): nothing when `[gp+0x1438]` (a switch that hides characters). It pushes a state and calls vtable `+0x3E4` (`gfx_set_character_lights`, `0x396690`, not a Ghidra function; read from the ELF): render kind 6 and a packet (a DMA `ret` of 12 qwords) of `FLUSH`, `STCYCL 1,1`, `UNPACK V4-32` of the characters' light set (`gfx+0x6BB0`, ten qwords) to VU 7, and `MSCAL 554`: pair 554 multiplies the ten qwords by 255 in place (`MULi`, all four channels), so a set's 1.0 is 255 for a rider where it is 0x80 for a model. The second texture is the environment map of the part's `envN` index (`gfx+0x10B0`), clamped both ways. The depth key is the root bone's position (the palette's `+0x30`) through `gfx+0x58A0` × `gfx+0x5920`, plus 16, at most 0x400.

| Part | Bucket | ALPHA_1 | ALPHA_2 | Alpha test |
|---|---|---|---|---|
| any, when the fourth argument is set | sorted | 7: Cs·As + Cd | 17 | none, AREF 20 |
| flag 0x8000 (`alph`, `ea` materials) | sorted | 5 | 12: Cs·FIX + Cd, FIX = the part's byte `+0x0A` | GREATER than 92 |
| others | opaque | 1 | 17: the environment map masked by the frame's alpha | none, AREF 20 |

All with ZTST GEQUAL; `[gp+0x1458]` turns ALPHA_2 17 into 3 (no environment map). Parts are 0x14-byte records at the model's `+0x20` (`+0x48` of them); each part's texture is first given TFX 3, **HIGHLIGHT2** (`0x37C708` → `0x368C78`, which writes its third argument into the texture's TEX0 bits 35–36; read 2026-10-08), so a rider's texel is T × C >> 7 plus the vertex alpha, its alpha the texture's own (TCC 1): the light set's alpha, the rim lobe, is a rim light added to the colour, and the parts' alpha tests and blends go by the texture alone. Checked in a race's RAM (`reference/ram/find0.bin`): every `charshp` texture record (the texture manager `[gfx+0x18F4]`, records at `+0x08` + 4i, TEX0 at `+0x38`) has TFX 3, TCC 1.

**Skinning.** Part flag 1: the part's bone matrices, then one `call` of its first chunk. Flag 0x100 (skinned): for each batch a `cnt` with its bone matrices (4 qwords each, picked from the palette by the batch's bone list at the model's `+0x3C`) `UNPACK`ed to VU 17 on, the bone count to VU 0x3FF, then `MSCAL 16` and `MSCAL 14`; then each of the batch's chunks ([rider.md](../formats/rider.md)) is `call`ed with `FLUSH` and `MSCAL 115` between. When any morph weight (`+0x40`, `+0x50` of them) exceeds 0.01, each chunk is followed by the chunks of the morph targets above 0.01, each with its weight passed as an integer plus 12800.0 (`UNPACK` to TOPS + 0xB4). The kind-6 program (`0x4345B4`, pairs 0–13 a jump table: `MSCAL` 0 → 115, 2 → 75, 4 → 407, 6 → 363, 8 → 251, 10 → 255, 12 → 16, 14 ends; the chunks on the disc end in `MSCAL 0` or, for a rigid batch, `MSCAL 10`; a shadow mesh's in `MSCAL 4`) does (read 2026-10-08): **16**, for each of the batch's bones (VU 17 + 4k, the count at VU 1023): the bone B times the world-to-clip matrix (VU 0–3; row vectors, B × V) written back over it, **B's own rotation rows kept at VU 117 + 3k**, and B's rows times VU 915–917 at 918 + 3k; **115** per vertex (UV `ITOF12`, normal `ITOF15`, position): the position by the matrix at its first address (the z word: 17 + 4k, so to clip space), **the normal by the rows at its second address (the w word: 117 + 3k, the bone's world rotation; not renormalised)**, so in world axes, then the quadratic with the coefficients at VU 7–16 (as pair 554 left them, × 255) on all four channels, held to 0–255 (`MAXx`, `MINIi` 255) and truncated (`FTOI0`): **the alpha is the set's fourth channel too**; ST × Q, XYZ through the screen scale and offset (VU 4, 5) and `FTOI4`; output after the batch's GIF tag, kicked; **255** the same for a rigid batch (one matrix for all, its addresses in the header); **75** adds the morph targets' offsets × their weights to the positions; **407** draws positions only (V4-32, the matrix address in w) with the colour the packet set: the shadow meshes; **363** rewrites the ST of the output just built from the normal through the rows at 918 + 3k (the bone by VU 915–917: the world-to-view rotation × diag(0.5, −0.5), + 0.5) and kicks it again: an environment map's second pass, which nothing in this build starts for a character (no `MSCAL 6` in `gfx_draw_character` or in the chunks), so the state's second texture and ALPHA_2 go unused. The kind-6 constants (`0x364798`'s case at `0x36539C`, view 0): the view block's `+0x80`–`+0xD0` to VU 0–5 (the world-to-clip matrix, the screen scale and offset), a GIF tag to VU 914, and to 915–917 the rows of the view block's `+0x00` matrix times the static matrix at `0x4FF580` (rows (0.5, 0, 0, 0), (0, −0.5, 0, 0), (0, 0, 0, 0), (0.5, 0.5, 1, 1), set once).

**The palette** (`gfx_blend_bone_palette`, `0x386720`, vtable `+0x37C`, from both character draws): each bone a weighted sum of input matrices (i16 weights in hundredths), into `gfx+0x13E8`. The flat-colour draw into the shadow texture (`gfx_draw_character_flat`, vtable `+0x324`, `0x37B088`, from `model_draw_flat` `0x310670`; read) takes only the parts with flag 1 (the shadow level's meshes are rigid parts): for each, a GIF packet setting RGBAQ to the colour (A, R, G, B) × 128 truncated (R, G, B, A order, Q 1.0), then each batch's bones with `MSCAL 16`, `MSCAL 14` and the chunk (whose `MSCAL 4` draws positions only, pair 407); under ALPHA_1 mode 1, ALPHA_2 11 with FIX 100, ZTST ALWAYS, ATST GREATER 20, no textures, one draw record of pass 1.

## Light sets

A **light set** is ten qwords (0xA0 bytes): the coefficients of the quadratic above, RGBA, in 0–1 units. The machinery (`0x388DB0`–`0x38A7A0`):
- `lightset_add_directional` (`0x388E58`, via `0x389070`): adds a directional light of a colour × scale: its direction projected on the order-2 harmonics and convolved with the cosine lobe, written straight into the polynomial (constants at `0x4A033C`: 0.282095, 0.488603, 1.092548, 0.315392, 0.546274, and Ramamoorthi and Hanrahan's 0.429043, 0.743125, 0.886227, 0.247708).
- `lightset_add_ambient` (`0x3890A8`): adds an RGB to the constant term. `lightset_scale` (`0x389360`) scales all ten. `lightset_add_scaled` (`0x3890E0`) adds another set × a colour × a scale.
- `lightset_from_irradiance` (`0x389788`, from `0x122048`): clears the target (`0x388DB0`), adds the default record of `0x5041F8` (index `[gp+0x12EC]`) tinted by `0x504210` (white), then `lightset_add_rotated`. **Nothing calls `0x122048`** (checked 2026-10-08, `code-calls`): dead code.
- **`lightset_add_rotated`** (`0x389808`, read 2026-10-08; arguments `f12` a scale, `a0` the target set, `a1` a position): the camera's eye from the graphics manager's camera (`gfx+0x10D8` vtable `+0x11C`, a world-to-view matrix: eye = −R·t); the line of sight d = position − eye, normalised (`VRSQRT`); its pitch atan(d.z / |d.xy|) (`math_atan` `0x31BCF0`); its yaw π/2 − asin(d.x / |d.xy|) (`math_asin` `0x31BBF0`, the cosine held to ±1), 2π − that when d.y < 0, 0 when |d.xy| is 0 or below 0.001 ([gp−0x26FC]). A set whose **alpha channel alone** holds a lobe, c₀ 0.495416 ([gp−0x2708]), y² −0 (`0x4A3D58`), z² −1.48625 ([gp−0x2704]), x 0.20466559 ([gp−0x2700]) (the other lanes are stack garbage, never read), is turned (`lightset_rotate` `0x389390`) by the 3 × 3 of (R_Y(pitch) R_Z(−yaw))ᵀ × the axes' swap at `0x500660` (rows (0, 0, 1), (−1, 0, 0), (0, 1, 0), set once), so its z is the line of sight; then `lightset_add_alpha_scaled` (`0x389170`) adds its alpha × scale × 0.75000656 ([gp−0x26F0]) to the target's alpha. Each turn is Rodrigues' formula about the unit axes at `0x4FEB50` (Y) and `0x4FEB60` (Z) (filled by the start-up constants `0x320018`: `0x4FEB30` (0, 0, 0, 1), `0x4FEB40` X, `0x4FEB50` Y, `0x4FEB60` Z, `0x4FEBA0` the identity), with `math_sincos` (`0x31B918`: sine to the first pointer, cosine to the second). **A rim lobe**: −1.486 z² is negative facing the camera or away and 0.3–0.7 across the line of sight, so the rider's alpha is high at its silhouette.
- **`lightset_rotate`** (`0x389390`, read; set, 3 × 3 row-major m, first and last channel): the quadratic re-expressed so its value at n is the old one at n·m (n a row vector): the squares and cross terms from m's products, the linear terms g' = m g; c₀ kept.
- **The riders' set** (`rider_lighting` `0x1220D8`, read 2026-10-08, each frame from `riders_draw` through `rider_lighting_if_visible` `0x1225C0` when `+0xB18`): `Rider+0x7C0` cleared, then overwritten with the view record's set (`fx_view_lightset` `0x2EDCE0`: `0x4F9DC0` + 0xF0 × view, the record's `+0x50`; [effects.md](effects.md), *The view records*); `lightset_add_rotated(the Lighting setting's second value (fx_view_lighting_value1 0x2EECD0), set, the hips' position)` (`rider_hips_position` `0x11FF48`: the model's `+0x2C` entry of `Rider+0x89C`); `lightset_add_world_light` for each non-null of the eight lights at `Rider+0x794` (picked by `rider_pick_lights` `0x122088` → `rtl_pick_lights(…, 8)` in `rider_tick_begin` when the tick and the rider's index agree modulo 3, and on other ticks under a condition not read: the near set's `+4` equal to the world's and `0x1448A8`); then the machine's lights (`+0x77C` → `+0xD30`): its ambient RGB (`lightset_add_ambient`; nothing in this build adds one) and its n lights (`0x389070` → `lightset_add_directional` with the colour at `+0x10` + 12k and the direction at `+0x50` + 16k): **only the trick boost's** (`fx_trick_glow_step` `0x2EAAF8`: (2, 2, 2) from (0, 0, 1) while `Rider+0x2EC` > 0, or 10 with the debug switch). `rider_draw` (`0x122448`) hands `+0x7C0` to the graphics manager's vtable `+0x22C` (`0x395020`), which copies the ten qwords to `gfx+0x6BB0` as they are. So the RGB is the WorldPainter's sets plus the lights, **the alpha the rim lobe alone** (no `irr.dat` set has an alpha term), which the riders' HIGHLIGHT2 adds to the colour: a rim light (*Characters*). In a race's RAM each rider's set has alpha c₀ 0.279 (0.495 × 0.75 × the setting's 0.75) and the lobe's axis along the line from one point, the camera, to each rider.
- **`lightset_add_world_light`** (`0x38A1F8`, read; set, position, a light record of [world.md](../formats/world.md) §8): a spot (type 1) or point (type 2) light as a directional light from its direction at the position; others add nothing. The reach (`light_point_geometry` `0x38A168`, `light_spot_geometry` `0x38A080`): d = light − p, nothing past the range (`+0x1C`); the distance and its inverse (1, 1 at d = 0 for a spot); a spot's cosine −(d̂ · its direction) must reach the outer cone (`+0x60`). The strength: the falloff in x = 100 × the inverse (1 from x ≥ 1; else by `+0x64`: 1 x, 2 x², 3 x³, others 1) × the intensity (`+0x14`) × the range fade (1 when the range is below 5000 or the distance at most 3750, else 1 − (distance − 3750) × 0.0008: [gp−0x26EC]…, [gp−0x26E0]…); a spot's × its cone (inside the inner cone `+0x5C` the cosine to the power `+0x65`: cases 0–4, else by squaring, a negative power through 1/cos; between the cones the inner cone's cosine to that power × (cos − outer) / (inner − outer)); held to 0–5; the colour (`+0x20`) × it through `0x389070`.
- **`lightset_add_directional`** (`0x388E58`, read; f12 a scale, f13–f15 the direction toward the light, the set, the RGB): for each of R, G, B (not A), k = colour × scale: L₀₀ = k·0.282095, L₁ = k·0.488603·(x, y, z), L₂ = k·1.092548·(xz, yz, xy), L₂₀ = k·0.315392·(3z² − 1), L₂₂ = k·0.546274·(x² − y²); c₀ += L₀₀·0.886227 − L₂₀·0.247708; x² += L₂₂·0.429043, y² −= the same; z² += L₂₀·0.743125; xy, zx, yz += L₂·0.858086; x, y, z += L₁·1.023328. `lightset_add_ambient` (`0x3890A8`): the RGB onto c₀. `lightset_scale` (`0x389360`) scales every lane in place; `lightset_add` (`0x389280`): dst = a + b; `lightset_scaled_copy` (`0x3892F0`): dst = src × f.

**The `irr.dat` records are the polynomial's ten coefficients** (confirmed 2026-10-08), in the light routine's order (c₀, x², y², z², xy, zx, yz, x, y, z), in world axes (Z up: the disc's sets have their largest term in z): `irradiance_load` copies them as they are, and `rtl_instance_lights` copies one straight into the set the kind-3 program evaluates. `ssx3_formats::irradiance` parses them and evaluates a set as routine 279 does.

**A lit world instance** (`gfx_draw_model` with instance flag 0x4000): the set is `rtl_instance_lights`'s (`0x2F5128`): the WorldPainter Lighting record at the instance's (x, y) (the query's location is the player's, gp+0x788; [worldpainter.md](worldpainter.md)), **its fourth name** (`xOBR1` on the disc: the objects' set) through the setting's getter `+0x144`, else its first (`+0x12C`), looked up by name (`irradiance_find` `0x38A7A0`, a `strcmp` per name, 0 when none matches; the index is cached in the name's first word behind the marker 0x00123400), else the default set gp+0x12EC; then the four strongest lights near it are added (`rtl_add_lights` `0x2F5818`: picked by `rtl_pick_lights`, each through `lightset_add_world_light`, so folded into the ten coefficients routine 279 evaluates; ported, `ssx3_fx::instance_light`). The record is rebuilt when the instance is new to the 32 records, or when its entry has flag 0x1000 and it has moved more than 10 cm, the base set re-fetched past 500 cm ([effects.md](effects.md), `rtl_instance_lights` in full). The 3 × 3 sent with it (`model_vu_lightset`'s second argument, `[sp+0x170]` in `gfx_draw_model`) is a copy of the instance's matrix or the object's world matrix before the model's scale vector is applied (`0x37E354`, `0x37EB2C`): **the normal is turned into world axes by the rotation alone**. **The default set** gp+0x12EC is 0 at start-up and set by `0x22E170` (from `section_load_event` and the section manager's restart) from the event: `APBR1`, or `BPBR1` for events 1, 11, 18, `CPBR1` for 2, 9, 12, 19, `DPBR1` for 3, 6, 15, 20, `EPBR1` for 4, 7, 10, 13, 16, 21. On the disc 41,093 of 41,106 instances stand on a Lighting record.

**The characters' routine (kind 6, pair 115)** turns the normal by its bone's own rotation rows (VU 117 + 3k, which routine 16 keeps before multiplying the bones by the view), so **the normal is in world axes**, and evaluates the quadratic on all four channels with the coefficients × 255 (pair 554), held to 0–255 and truncated. (Corrected 2026-10-08: the first pass had the normal in the camera's frame and the set unscaled.) The texture is HIGHLIGHT2 (*Characters*): the colour T × C >> 7 + the alpha, the alpha the texture's. Ported: `ssx3_fx::light`, `ssx3-game`'s `rider_light.rs` and `RiderMaterial`.

**The machine's lights** (`+0xD30` of a rider's machine): `0x392868` clears (colour and count), `0x3928A8` adds an ambient RGB, `0x3928E0` adds a light (an RGB at `+0x10` + 12k, a qword at `+0x50` + 16k), `0x392930`, `0x392938` set `+0xA0`, `+0xA4`. `rider_draw` passes `model_draw` (`0x310368`) a third argument (`+0xA4` set, the trick boost's, or the trick level `Rider+0x2F4` > 10) for the parts whose record's first word is 2 (the part id: the board's flex, [rider.md](../formats/rider.md)) and a fourth (`+0xA0`, set by nothing in a race, or `+0x2F4` > 10) for the others; set, `gfx_draw_character` draws every part of that kind sorted with ALPHA_1 mode 7, Cs·As + Cd: additive, by the texture's alpha (HIGHLIGHT2 passes At). Ported: `RiderMaterial::set_additive`, from `rider_light.rs` each frame.

## Terrain: the extra passes

**The environment pass** (`bezier_draw_env_pass`, `0x38CCB8`, read again 2026-10-08; ported: `ssx3-game` `gs.rs`, `TerrainMaterial`): for a patch with flag 0x20 or 0x40, from `bezier_draw_cached_patch` and the mixed list's `0x38C970`, unless `[gp+0x1400]` (0 at start; a debug toggle). Its state is the current one with no first texture (`+0x10` = −1), the second the patch's i16 `+0x1A4`, clamped both ways (word 0 `|= 0x30`), ALPHA_2 mode 2 (Cs + Cd) or, with flag 0x40 (header bit 22), 17 (Cs·Ad + Cd). A negative `+0x1A4` takes the renderer's default `gfx+0x10A8`, which the GameModule's draw (`0x22B114`, per view) and the front end's (`0x1A05D0`) set to `gfx+0xF50[gfx+0x24]`: effect texture 46, **`spec`** (`vfx_man_base_init` `0x2EFCC0` sets `gfx+0x24` = 46, `+0x44` = 49 `pspc` (into `+0x10AC`), `+0x84` = 47 `rim_`, `+0x64` = 68 `gltr`), the instances' environment map too.

The packet: STMASK 0x40404040 and a masked UNPACK V3-32 of the patch's **normals** to VU +64 (w from the ROW register, which every cached block sets to (0, 0, 1, 1): `0x38C2D8`, below), a REF to the manager's normal cache (`+0x1C4`, `+0x1C8`, `+0x1CC` by level, 12 bytes a vertex, slot at the cache record's `+8`); the matrix `+0x360` (UNPACK V4-32 to +128); `MSCAL` of the level table's entry 8 + clipped. The normals are built with the patch's cache (`0x3742E0` → `0x374058`, when the patch has the flags): the patch's 16 power-basis coefficients through the level's basis table (`+0x190`, which the positions use alone, `0x373CC0`) and a second table (`+0x310`, read as its derivative by use) give ∂P/∂v and ∂P/∂u at each grid vertex, v-major like the positions, and n = ∂P/∂u × ∂P/∂v normalised (a zero cross product left as zero): the port's `Patch::normal`.

Routine 377 (entries 297, 304) transforms nothing: routine 883 maps each normal as (n, 1) · M, keeping x and y (z, w = 1), into the second UV set at +128, over the matrix it has just loaded; then 390 (or the clipped 424) rewrites the ST of the strip packets **the patch's own draw left at VU 96 and 289**, times the Q its transform stored in each ST's w (so interpolated with perspective, as the lightmap's), and kicks them again with the context-2 tag. With α, β from the eye (the flush, above):

**u = ½ + ½ (n.x sin β + n.z cos β), v = ½ − ½ (n.y sin α − (n.z sin β − n.x cos β) cos α)**

a lookup by the surface's normal that slides as the camera travels (0.05 rad a metre along x or y); a flat patch takes one colour of the map, a curved one a gradient.

**It needs the patch's own draw just before it.** The draw list keeps them together: the pass's record has `+0x1E` = 1 (the patch's 0), and the list build (`0x3628B0`) neither hashes nor sorts such a record but links it after the one before (that node's `+0x18` → it, `+0x14` = 1); the hash's lookup (`0x394B50`) skips nodes with `+0x14` set, so no later patch's draw is merged in after it. **Ad** is then the lightmap pass's alpha: the GS writes As unblended to the frame's alpha, the lightmap pass's As is the lightmap's alpha (MODULATE by 0x80, TCC 1), with FBA 0 and no FBMSK (FRAME at `0x382F0C`: `gfx+0x5A84` | `+0x5A50` << 16 | `+0x5A3C` << 24), and the frame has an alpha channel: the game asks (`0x3760B8`) for a 512 × 512 mode with a 24-bit display, **32-bit frame** and 24-bit Z, and `0x375E38` finds the table's (`0x44B040`) mode whose frame PSM (`+0x94`) is 0, PSMCT32. So per channel, with E the map's texel and L the lightmap's:

**pixel = min(pixel + E × L.a >> 7, 255)**

strong where the lightmap's alpha is high (sunlit snow, up to 151), faint in shadow. On the disc every flagged patch has both flags (0x60, mode 17) and a texture 62, 198 or 297 (none negative); location 8 has 87, all 62. The port draws the pass in the same shader as the other two: the normals as a vertex attribute (on these groups' meshes only), the angles from Bevy's camera position, the normal interpolated instead of the coordinates (the same, the map being linear). The riders' shadows' redraw of a patch (`gs_terrain_shadow.wgsl`, *The shadow pass*, below) repeats it before taking the shadows off, as the game's shadow pass works on the pixel the environment pass left.

**The shadow pass** (`bezier_draw_shadow_pass`, `0x38CF98`, for 8 × 8 patches and mixed-LOD ones; the 4 × 4 and 6 × 6 levels never test; ported: `ssx3_fx::shadow`, `ssx3-game`'s `shadow.rs`): **the projected shadows on the terrain.** `shadow_submit` ([rider.md](rider.md)) hands each rider's shadow to vtable `+0x21C` (`gfx_add_shadow`, `0x37D298`), which appends a 0xA0-byte record at `gfx+0x13F0`: `+0x00` the centre, `+0x10` the shadow's clip matrix (the shadow's `+0x90`), `+0x50` its texture matrix (`+0xD0`), `+0x90` 1.0, `+0x94` the shadow's texture. `bezier_patch_shadow_mask` (`0x38C558` → `gfx_shadows_touching_box` `0x37DAC8`) tests the patch's box against each record's clip matrix (vtable `+0x2EC`) and returns a bit per shadow not wholly outside; for each set bit the pass draws the patch again with the shadow texture as the second texture (clamped), the record's texture matrix in the packet and entry 6 + clipped (routine 364: coordinates from the positions), under the flush's state (ALPHA_2 mode 8, (Cd − Cs)·As). The texture is PSMCT16 (`shadow_alloc_texture` registers type 2), whose alpha comes from TEXA, which the frame's draw environment (`0x382F50`…, register 0x3B) sets to TA0 = TA1 = 0x80: **As is 1 everywhere, so the pass is pixel − texel**, held to 0 by COLCLAMP. Cleared to black and drawn in a 0.3 grey (38, kept as 32 in five bits), the shadow takes 32 off each channel where the rider is and nothing elsewhere. Routine 364 (and 377 for the second UV set) gives each vertex (s, t) = the matrix (TOPS + 128–131, the record's `+0x50`) × the position, Q 1 (affine). The box test (`0x37D9C8`, `vtable +0x2EC`, not a Ghidra function: VU0 microcode at pair 174 through `VCALLMSR`): the eight corners by the matrix (row vectors), `CLIPw` each; outside (1) when one face's flag is set for all eight, crossing (2) when any flag is set, else inside (0). So rider shadows fall only on the nearest terrain (8 × 8 and transition patches, within about 30 m), never on models, and on the whole of each patch the box reaches (any part of it above the rider too).

**Sparkles** (ported: [ssx3_fx::sparkle](../../crates/ssx3-fx/src/sparkle.rs), drawn by `ssx3-game`'s `sparkle.rs`). After the flush, `sparkles_draw_all` (`0x38D4B8`; nothing while `[gp+0x1408]`) pushes a state of **layer 4, kind 4** (the particles' program), the texture `gltr` (`gfx+0xF50` + 4 × `[gfx+0x64]`, 68, set by `vfx_man_base_init`), ALPHA_1 mode 21 (**Cd × As + Cd**: the frame brightened by the sparkle's alpha), ATST GREATER 92, ZTST GEQUAL, Z writes off, the sorted bucket and no sort key, and calls `bezier_draw_sparkles` (`0x38D1E0`) for every patch of the all-8 list and every mixed one with an edge of 8 (so only patches within about 30 m, *The tessellation, per patch edge*, above): for patches with header word 3 bit 23 (material flag 0x80; 18,500 of the 30,644 patches, the snow), a count of the patch's box diagonal squared × `[gp+0x1270]` (the "PS2 Sparkle Count", 8.0) × 1/3,000,000 (`[gp−0x26BC]`) × `gfx+0xC4` (view record 6's **Surface** setting, `vfx_view_settings_apply` writing `gfx+0xAC` + 4 × the record: 1.0 by default, `0x2BC6A8`), truncated and halved below the 8 × 8 level (which those two lists never are); a packet of 22 qwords to VU TOP (the patch's 16 coefficient qwords `+0x40`, the sparkle matrix `+0x3E0`, the colour 128 × 4 `+0x420`, the sizes (10, 0, 3) and the count `+0x430`) and `MSCAL 652`. The kind-4 constants (`0x364DDC`): VU 0–3 the camera's world-to-clip matrix (the view block `+0x80`), 4–5 the screen scale and offset with their Z × 1/16 (ftoi4 scales it back), 6 the projection's x and y scales (`+0x40`, `+0x54`).

**The sparkle matrix** (`+0x3E0`, built by the flush from the camera's place): the identity turned about X by the camera's y, then about Y by its x, then about Z by its z (axes `0x4FEB40`–`0x4FEB60`), each × `[gp+0x126C]` (the "Sparkle Spin Scale", −0.0045) × 1/2π, its fraction × 2π, each turn on the left (Rodrigues' rows).

**The routine** (kind 4, pairs 652–803): the direction the sparkles are lit by is the clip matrix's row for the world's Z (VU 2) through the sparkle matrix, its third row taken for both the depth and the w terms (VU TOP + 18 loaded twice). It seeds the VU's random generator from sums of the patch's first four coefficient qwords and 1.0441176 (`0x3F85A5A5`), then for each of the count: RINIT and RNEXT three times for a direction (each − 1.5: within ±0.5), twice more for (u, v), each seed the sum of the last ones and the last candidate's u², u³, v and v³, so the sparkles of a patch fall in the same places every frame. A candidate shows when its direction's dot with the lit direction is not negative: at the patch's point (u, v) (the coefficient rows by u³, u², u, 1, then across them by v³, v², v, 1) raised 12 cm, its vertex alpha min(dot, 1) × 128, its colour 128; skipped when its clip flags put it outside. Each is a sprite between the point ± a half-size of |VU 6 × 10 × the screen scale / w| (10 cm at its depth) held to 0–3 pixels, ST (0, 0) to (1, 1), up to 70 a batch, kicked (`XGKICK`) and double-buffered. The Detail System's "Enable" word `[gp+0x1268]` is read only by the debug menus.

**The board trails** (`trail_draw`, `0x3869C8`, vtable `+0x2CC`, from `fx_trails_draw`; [effects.md](effects.md), *The board's track*): one draw record on **layer 3**, render kind 3 (the models' program), the default state with ZTST ALWAYS and Z writes off, ALPHA_1 mode 5, the texture `btrl` (`gfx+0xF50` + 4 × `[gp+0x14FC]`, 55 from `vfx_man_base_init`; `data/textures/effects.ssh`), and a packet of raw GS registers between batches of strips. Each batch (`trail_draw_pair` `0x387A10`, through `0x386860` for every trail with the batch's fade (0, 0) and `0x386920` with the trail's own (0, 1/16)) sends two strips' sections, at most 36 at a time (overlapping by one, the ring's wrap split into two uploads), with a GIF tag of PRIM 4 (flat, untextured) or 0x5C (Gouraud, textured, blended) and the batch's fade start and step, and starts the kind-3 program at pair 1857 (1856 after a reset of `[gp+0x12C8]`): it copies the first strip, interleaves the two into a strip a₀ b₀ a₁ b₁ …, multiplies each pair's alpha by clamp(start + k × step, 0, 1) (so the oldest 16 sections fade in), then runs pair 599, the strip routine (positions through the view matrix, ST divided by w, ftoi4). The passes:
1. FRAME the frame with FBMSK 0x00FFFFFF (alpha only), ZBUF with ZMSK, TEST ZTST ALWAYS: the footprint (strips 0 to 1, the crests) flat and untextured, its fade start and step 0: alpha 0 into the frame.
2. TEST ZTST GEQUAL, FBA 1: the footprint again; where it lies in front the alpha's top bit is set.
3. FRAME the Z buffer as PSMCT24, TEST DATE with DATM 1 and ZTST ALWAYS, FBA 0, the screen transform's Z scale and offset (VU 4, 5: `gfx+0x5840`, `+0x5850`) zeroed: the footprint a third time, flat. Read as clearing the depth to the far plane where the second pass marked the footprint in front, so that the groove, which lies below the snow's surface, can show: the exact effect of a PSMCT24 write into the Z buffer under DATE is not confirmed.
4. FRAME the frame again, TEST GEQUAL, FBA 1 when the "Draw Fixup Layer" switch `[gp+0x14F4]` (1) is on: the five faces (2–0, 0–3, 3–4, 4–1, 1–5) textured with the trails' fades, without writing Z.
5. With the switch on: TEST DATE with DATM 0 and GEQUAL, the footprint textured (strips 0 to 1), then TEST GEQUAL again: the footprint's top drawn where the alpha's top bit stayed clear, which needs the depth test the second pass failed, so it adds nothing the faces left.
The depth the third pass cleared stays clear: the fog after layers 0–5 then fogs the groove as it does the sky.

## Full-screen passes

**Depth fog** (`fog_draw_view`, `0x36A6C8`, per view after layers 0–5; the debug "Depth Fog Menu": enable `[gp+0x124C]`, on in the race and off in the front end, override `[gp+0x1250]`). The settings, `gfx+0x6C64` + 0x20·view: near distance, far distance, mode, density, 1.0, colour RGB. In the race they come from the WorldPainter's fog layer each tick (`vfx_view_settings_apply`, [effects.md](effects.md)): value 0 the density (1.2–10 on the disc), 1 the near distance (3000 cm), 2 the far distance (7000–20,000 cm), 3–5 the colour, and the mode always 1; they pass through the globals `[gp+0x1254]`–`[gp+0x1260]` and `0x504120` and are copied in by vtable `+0x39C` (`gfx_apply_view_settings` → `fog_copy_settings` `0x36A668`). Debug defaults: near 8500, far 30,000, mode 1, density 5.

`fog_build_clut` (`0x369EF0`) projects the near and far distances through the view's projection, takes z/w as an integer shifted right 8 and clamped to 0–255 (n for near, f for far; the Z test is GEQUAL, so nearer is larger), and when they, the colour, the mode or the density changed since the last frame (`[gp+0x29B8]`… per view), rebuilds a 256-entry CLUT (in the GS's CSM1 order: index bits 3 and 4 swapped): each entry the fog colour × 255 with alpha = the **visibility** × 128 for that depth index i:

| Mode | Visibility for i < n (i ≥ n: 1) |
|---|---|
| 0, linear | (max(i, f) − f) / (n − f + 1) |
| 1, exponential (the race's) | exp(−0.1 × density × t), t = (n − max(i, f) + 1) / (n − f + 1) |
| 2, exponential squared | exp(−(0.1 × density × t)²) |

(the exponential by its Taylor series to the seventh power, Horner's form, 0.1 at `0x4A01CC` and 1/5040 … 1/6 at `0x4A01D0`–`0x4A01E0`; held to 0–1, then × 128 truncated). So the fog grows from the near distance to the far one, measured in depth-buffer steps rather than in centimetres, and stays at 1 − exp(−0.1 × density) beyond (39 % at density 5, 63 % at 10). Then the draw: the CLUT goes to GS memory (`0x36A528`); `fog_copy_depth_to_alpha` (`0x36A960`, twice, for the two halves of the frame's width) copies **bits 8–15 of the Z buffer into the frame's alpha**: the 24-bit Z buffer read as PSMZ16 texels (TEX0 PSM 0x32, DECAL, TEXA 0/0x80) by 8-pixel-wide sprites whose texels lie 8 pixels left of them, written into a PSMCT16 view of the frame (FRAME PSM 2) with FBMSK 0x3FFF, which in a 16-bit format leaves only the top byte of each 16-bit pixel writable: so each frame pixel's upper half (B, A) takes the Z word's lower half's top byte into A. `fog_apply` (`0x36AC98`) draws the frame over itself as an 8-bit indexed texture of its alpha (PSMT8H, DECAL, RGBA) through the CLUT, with ALPHA 1, (Cd − Cs)·As + Cs, **as sprites at Z 0xFFFF under ZTST GREATER** (TEST 0x70000): **pixel = fog + (pixel − fog) × visibility**, only where the stored Z is below 0xFFFF, whose index Z >> 8 is then exact. Nearer pixels (whose Z would wrap) are left alone.

**The projection the fog reads** (`render_set_projection`, `0x376798`; `gfx_add_view` `0x3861D8` copies `gfx+0x6AF0` to the view's `+0x5930`, row vectors): m00 the x scale, m11 the y scale, m20, m21 the screen centre, m23 = 1, **m22 = −S × n / (f − n)** and **m32 = −f × m22** + the view record's `+0x1C`, with S = 16,777,215 when the Z buffer is 24-bit (`gfx+0x5A40` = 0x31, PSMZ24, which the passes' ZBUF registers confirm) and 65,535 otherwise (`0x4A02A8`, `0x4A02B4`); n and f the camera's planes (30 and the far plane, [camera.md](camera.md)). So Z = S × n (f/d − 1) / (f − n) at view depth d: S at the near plane, 0 at the far one. On a 300 m far plane, Z falls below 0xFFFF past about 61 m: **the fog only reaches what lies beyond about 61 m**, and the near distance (3000 cm) always clamps to index 255. The sky (Z writes off) keeps the cleared depth, index 0: it takes the full fog.

**The fog setting** (type 5, `wp_fog_new` `0x2BC4F0`, vtable `0x484950`: the distance, then each value current and target at `+0x08` + 8·k): density 0, near 3000, far 30,000, colour (0.43, 0.55, 0.71) (`0x49E784`–`0x49E794`), the distance −99999; blend `wp_fog_blend` (`0x2BCC60`: value = f² × the record's + (1 − f²) × value, the target the record's), equality (`0x2BD860`: all six), reset (`0x2BDE30`: near, far and the colour to the same defaults from `0x49E7C4`, the distance 0; **the density is kept**). With density 0 `fog_draw_view` draws nothing (it skips a mode-1 fog of density 0). The camera's view record (6) asks it each tick at the eye, with the record's rate ([worldpainter.md](worldpainter.md), *The query*), and `vfx_man_tick` applies records 6 and 7 to screen views 0 and 1 (`0x4A3540`). The "Height Fog Menu" (`[gp+0x12DC]`–`[gp+0x12E4]`) and "XBox Skybox Density Scale" are read by nothing but the menus.

**Light glow** (`glow_draw_view`, `0x36C2D0`, per view after layers 6–8; enable `[gp+0x12F0]`, override `[gp+0x12F4]`; settings `gfx+0x6CD4` + 0x1C·view from the WorldPainter's light-glow layer): skipped when its two strengths and `[gp+0x1310]`, `[gp+0x1314]` are all 0. A bloom: the frame shrunk into a buffer of 2^`[gp+0x12F8]` (`0x36B518`), the threshold subtracted and the rest scaled (`glow_threshold` `0x36BCC8`: a flat sprite with ALPHA (Cd − Cs)·FIX, Cs the threshold, value 0 × 127.5, FIX `[gp+0x1300]` × 127.5, into a 24-bit buffer), three rounds of halving and adding back (`0x36B518`, `0x36BED8`), then FRAME and XYOFFSET restored. The sub-passes are skimmed. Read (2026-10-08; the call sites from the disassembly, Ghidra drops their stack arguments): with s the view's seven settings (`gfx+0x6CD4` + 0x1C·view: `gfx_apply_view_settings` `0x386190` copies them each frame from the globals `[gp+0x12FC]`–`[gp+0x130C]`, `[gp+0x1318]`, `[gp+0x131C]` through `0x36C280`, which `vfx_view_settings_apply` fills from the query; the fog's and the tint's go the same way), the four rounds' strengths are (int)(× 127.5) of `[gp+0x1310]` and `[gp+0x1314]` (0, written by nothing but the debug menu: rounds 0 and 1 add nothing back) and of s5 and s6 (all 0: nothing drawn). The setting (type 6, `wp_lightglow_new` `0x2BC558`, vtable `0x484718`: blend `0x2BCD90` as the fog's, equality `0x2BD8F8` all seven, reset `0x2BDE68`, getters `0x2C1218`–`0x2C1248` the current values): seven values from (1, 1, 1, 1, 1, 0, 0), the record's in order, reset to those with the distance 0. Two buffers of N × N, N = 2^`[gp+0x12F8]` (8: 256), at `[gfx+0x5A80]` × 32 and 0x400 blocks on. (1) **The shrink** `0x36B518`: the view's rectangle of the frame into buffer A, one tap, no offset, strength s3 × 127.5. (2) **The threshold** `glow_threshold` (`0x36BCC8`): over A a flat sprite (PRIM 0x146) of colour s0 × 127.5 with ALPHA 0xA1 and FIX the global s1 × 127.5: **(Cd − Cs) × FIX >> 7**, held at 0. (3) Three rounds k = 0, 1, 2: with strength k set, **the add-back** `0x36BED8`: the buffer over the view's rectangle (bilinear, region-clamped, MODULATE with the strength in all four bytes) with ALPHA 0x29 and FIX s4 × 127.5: **frame × FIX >> 7 + glow × strength >> 7** (the frame as CT24, its alpha kept); then **a halving** `0x36B518` into the other buffer (B, A, B) at half the size, four taps of strength s2 × 127.5 / 4 at ±(`[gp+0x1320]` × 16) sixteenths (`[gp+0x1320]` = 2.0: 32, two pixels). (4) With strength 3 set, a last add-back from the last buffer. **The resample** `0x36B518(strength, gfx, source, its width, x₀, y₀, w, h, target, its w, its h, offset o, taps, packet)`: into a CT24 buffer (FBMSK 0xFF000000: the alpha kept), ZTST ALWAYS without Z writes, the source as a 1024 × 1024 CT24 texture, bilinear (TEX1 0x60), region-clamped to its rectangle, MODULATE with the vertex colour strength / taps (truncated), alpha 0x80; the first tap without blending (PRIM 0x116), each next one added (PRIM 0x156, ALPHA 0x68 with FIX 0x80: Cs + Cd), the taps at (−o, −o), (+o, +o), (+o, −o), (−o, +o) about u from x₀·16 + o + 8 across w·16 − 2o (v likewise), in 32-pixel strips of the target. On the disc s6 is 1 on most glow records (locations 6, 15, 16, 22, 23 and others; location 8 has none), s5 only at 48: so the frame × s4 plus the 32 × 32 buffer. Ported: `ssx3_fx::glow` (the query, `Glow`), `ssx3-game` `glow.rs` (the buffers as textures, the add-backs in one pass after the fog's).

**Screen tint** (`tint_draw_view`, `0x38FFF0`, per view after the glow; enable `[gp+0x1500]`, override `[gp+0x1504]`; settings `gfx+0x6CA4` + 0x18·view, six values from the WorldPainter's screen-tint layer through `[gp+0x150C]`–`[gp+0x1520]`, copied by `tint_copy_settings` `0x38FFA8`): skipped at (1, 1, 1, 0, 0, 0). `tint_apply` (`0x390138`): the frame drawn over itself as a texture with the vertex colour (v0, v1, v2) × 127.5 (MODULATE, no blending: **pixel × (v0, v1, v2)**), then, when any of v3–v5 is positive, flat sprites with ALPHA Cs·As + Cd adding (v3, v4, v5) × 127.5. In detail (read 2026-10-08): each value × 127.5 truncated into its byte (`cvt.w.s`), so a 1 is 127 and MODULATE's T × 127 >> 7 darkens by a step whenever the pass runs (it is skipped only at exactly (1, 1, 1, 0, 0, 0)); the frame read as a 1024 × 1024 CT32 texture, nearest (TEX1 0), clamped, at texel centres, in 32-pixel strips; FRAME the view's, ZBUF masked, TEST ZTST ALWAYS; the sprites' alpha 0x80, so + the byte; both held to 255. Ported: `ssx3_fx::tint` (the query, `Tint`), `ssx3-game` `tint.rs` (a full-screen pass after the fog's, on the frame's 8-bit values).

**Lightning** (the `ScreenTint` toggle; `lightning_tick` `0x3907B0`, called through a pointer; read 2026-10-08): while `[gp+0x1534]` (set each tick by `vfx_view_settings_apply` from the object at the GameModule's `+0x84` → `+0x28`: its first word 1, or `0x2F7908` of it true; not read further), idle (the tick `[gp+0x15C0]` < 0) a strike starts when a `rand_clock` fraction falls under (weather value 10, `[gp+0x153C]`)² (on the disc only locations 41, 0.06, and 48, 0.02): `lightning_start` (`0x390A18`, also script native 92) with f = (fraction × 1.98 + 0.02) × 100,000 (cm, `0x4A03C4`–`0x4A03CC`) kept at `[gp+0x15D8]`, the tick and strength 0, and the thunder's countdown `[gp+0x15DC]` = f × 0.0018072289 (`0x4A03D0`: 553 cm a tick, about sound's speed), counted down each tick; `0x390A48` (from `audio_tick`) is true once when it reaches 0, and `sound_thunder` plays ([sound.md](sound.md)). Each tick of a strike the tick t goes up by one (or to the forced phase `0x4A3FA8`, −1), and the flash's colour `[gp+0x15C8]`–`[gp+0x15D0]` and strength `[gp+0x15C4]` follow four phases of 2, 2, 2 and 7 ticks (`0x4A3FB0`–`0x4A3FBC`): t ≤ 2 colour (1.584, 1.905, 1.998) at t/2 × 0.4; to 4 the same at 0.4; to 6 (0.3333, 0.43, 1.99) at 1.0; to 13 (0.75, 0.75, 2.0) at (1 − (t − 6)/7) × 0.5; then idle, (1, 1, 1) at 0 (`0x4A3FC0`–`0x4A3FEC`, `0x4A3F7C`); the blend mode `[gp+0x15D4]` 5. **The flash** (`0x390A70`, through a pointer): with a strength, a 2D quad over the view (0–640 or one half of it, 0–480) in the state `0x500E20` with ALPHA_1 mode 5 (`gs_set_alpha`: 0x44, **(Cs − Cd) × As >> 7 + Cd**, so an As over 0x80 overshoots), its vertex colour (int)(strength × colour × 255) and alpha (int)(strength × 255) handed to the 2D draw (vtable `+0x23C`). Not read: how that draw packs values over 255 (the colours' blue reaches 507; taken as the GS's packed RGBAQ, each word's low byte), where in the frame it falls, and how often the tick runs. Ported (2026-10-08): `ssx3_fx::lightning`, `ssx3-game` `lightning.rs` (each race tick, the flash a full-screen pass after the screen tint, the thunder from the location's bank 8).

## The sky

The `SkyBox` object (GameModule `+0x14`, [gameflow.md](gameflow.md); 0x18 bytes, `skybox_new` `0x353588`: vtable `0x48E978`, `+0x10` its location, −1, `+0x14` its instance, none) draws one world instance itself (`skybox_draw`, `0x3535D8`, the vtable's `+0x24`, called by the GameModule's draw `0x22AFF8` before it adds the view; unless `[gp+0x1454]`): the matrix is the identity moved to the camera's position (`0x2D1948(0x2D1980())`: the camera list's (`GameModule+0x84`) camera of the view being drawn (`+0x14`), its eye `+0x20`), the state pushed on **layer 0** with clamping both ways (word 0 bits 2–3), **Z writes off and ZTST ALWAYS** (word 1 bit 22, bits 23–24 = 2), no alpha test, AREF 20; the instance's flag 2 is cleared and 4 set (so the world's draw test skips it) and it goes to `gfx_draw_model` (`vtable +0x2FC`) with a fade of 1.0, its material table, that matrix and draw flags 0x5420 (0x400 no culling, 0x20 clipped; 0x1000 and 0x4000 are tested nowhere in `gfx_draw_model`, only passed to the VU header). So the sky is a model around the camera, drawn first, behind everything; the instance's own rotation is not used, its scale is (the model draw's). The WorldPainter's "sky box" value is not used for the sky ([main.md](main.md): the draw policy reads it).

**Which instance** (`skybox_set_location`, `0x3537B8`): the location's first instance (the location's block table, its instance list's first entry) when the location has instances (its stream-index record's kind-3 count, `+0x26`), else none; `skybox_clear` (`0x353860`) empties it (location −1). The sky locations are the stream index's `ASKY` … `ESKY` (10, 17, 26, 34, 47), sections 44–48 of the back end's area table (`0x43DE54`, area type 4), one instance each. Loading an event (`section_load_event`, `0x22D078`) loads its sections, then **the event record's word 2, its sky section** (`0x442090` + 0x28·event; 44 for Snow Jam and the A peak's events, 45 B, 46 C, 47 D, 48 E: [ssx3_fx::sky](../../crates/ssx3-fx/src/sky.rs) has the table) and section 43 (`TRANSP`); nothing else unloads 43–48. When a section of area type 4 finishes loading, the section tick hands it to `0x22DE48` (it becomes the pending sky, `+0x1AC`, flag `+0x1A8`); once the start allows (`+0x1A4`, set by the start state's tick when the NIS is idle, or native 68's mode 5), `0x22DE88` unloads every other sky section (44–48) and gives the SkyBox the pending sky's location (`skybox_clear`, `skybox_set_location`) if it isn't the one shown. So a race shows its event's sky.

**The sky model** (all five alike: 18 objects under one root, 1.5 m across, about the instance's origin): a dome (object 0: ±150 cm across, −25 to +50 cm high, material flags 0x19, opaque), a cap below (object 1, 0x1B), eight panels of mountains in a ring of radius 95 cm (objects 2–9, −31 to +31 cm, 0x1F: blended, alpha-tested) and eight below them (objects 10–17, 0x1B). Without Z, the draw order makes the picture: the records sort opaque first, then alpha-tested, then sorted (all of the sky's meshes share one depth key), each bucket by texture (the highest first, the key being drawn in reverse), so the dome goes down first and the panels last, over it.

## The frame

**Order** (`renderer_build_lists`, from `gfx_end_frame` `0x377550`, vtable `+0xA4`, which the GameModule's draw and the other modes call once a frame): the records sorted by layer, bucket, kind and texture (above), sent as
1. layers 0–5 (the sky on 0, the terrain on 2, models), then the **depth fog** per view;
2. layers 6–8, then the end of the frame's first DMA part, then the **light glow** and **screen tint** per view;
3. layers 9 and up (not tinted, glowed or fogged).

**The render thread** (`render_thread_loop`, `0x3822A0`, started by `gfx_init`): `gfx_end_frame` builds the VIF1 and GIF chains into the current half of the double-buffered packet memory, marks it ready and flips halves (then empties the draw list `0x362790`, the texture manager's frame `0x366E98`, and resets the state stack). The thread, woken by a semaphore, waits for the DMA and the GS to be idle, sends the first part (GIF chain, then VIF1 chain); the VIF1 end interrupt (`0x3821C8`) moves to state 2; the thread then calls the after-frame callback (the lens effects' depth read-back, [effects.md](effects.md)) and sends the second part; the next VIF1 end moves to 4; the vertical-blank handler (`0x382138`) counts blanks and once `gfx+0x5AB8` have passed moves to 5, and the thread swaps and clears (`0x382630`). So the lens flares' visibility is read from the depth of layers 0–8, and the frame rate is capped by `+0x5AB8` blanks a frame.

## 2D and text

The UI's rectangles and quads (`0x38DC68`–`0x38E8E0`, from the UI framework) fill four 0x30-byte vertices (a qword of position (x, y, 0, 1) at `+0x20`; the others texture coordinates and colour) and call vtable `+0x23C`, `gfx_draw_strip` (`0x3793A0`, 40 callers): a triangle strip of such vertices in batches of up to 72, under render kind 3 for the call, PRIM 0x5C (textured) or 0x4C (when the state has no texture), `UNPACK`ed to VU 0 and drawn by the kind-3 program's pair 599, one draw record per call. Text goes through the fonts (`0x391800`, `0x391980`) to vtable `+0x284` (`gfx_draw_glyphs`, `0x378348`, read: [ui.md](ui.md), *Fonts*) and `+0x28C` (`0x378B68`, skimmed): glyph quads. The view stack (vtable `+0xAC` push, `+0xB4` pop) brackets 2D drawing in the HUD, the front end and the debug screens.

## Open questions

- What writes the World table's states 6 and 3 (the streaming), and what clears flag 2 on emitter instances.
- How the octree's near sets (`0x332880` for the riders, `0x330F18` for the lit instances' boxes) hold the lights (which nodes a light is placed in), and whether the directional lights take slots in them.
- The VIF snippets at `0x508E00`–`0x508E20` spliced into flagged meshes (built at run time, not read).
- The glow's sub-passes (`0x36B518`, `0x36BED8`), the frame clear (`0x382630`), and where the occluders come from.
- Verify in PCSX2: one terrain patch's two passes; the fog's curve against depth; a rider's colour against its light set.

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
| `0x22C780` | `world_draw_object8_list` | read | Both type-8 lists (unclipped, clipped) to `GameModule+0x1C`: `0x2E2CC0`, `0x2E2D20` each, `lensfx_objects_end`, with `+0x6494` set meanwhile ([effects.md](effects.md), *The sun, glows and lens flares*). |
| `0x22C610` | `world_draw_patch_list` | read | LOD begin, each patch submitted, the manager's `+0x2C`, LOD end. |
| `0x22C1A0` | `patch_lod_begin` | read | Camera position, the line through (2 near², 3) and (2 far², 1), the manager's `+0x8C`. |
| `0x22C400` | `patch_lod_submit` | read | Per-edge vertex counts from the corners' squared distances (table `0x4A2390`); to the manager's `+0xAC`. |
| `0x22C3A8` | `patch_lod_end` | read | The manager's flush (`+0x94`). |
| `0x375548` | `gfx_new` | read | Allocates the graphics manager (0x75E0, `PS2GraphicsMan`), constructs it. |
| `0x394DD8` | `gfx_construct` | read | Base constructor `0x368CC0`, vtable `0x492BD0`. |
| `0x375580` | `gfx_init` | read | VU0 microcode, DMA and VIF reset, packet buffers (0x199940 and 0x4CC40 bytes), a semaphore pair, the render thread (`0x382280`) and the GS and VIF1 interrupt handlers (`0x382100`, `0x382190`), video modes, the draw list (`0x3948A0`, `0x362480`), the texture manager (`0x366AB0`), the default state (`0x500E20`), the background black, constants at `0x504130`–`0x507DCC` (not followed). |
| `0x388BE8` | — | read | `vtable +0x7C`: the background colour (RGB floats × 255) into `+0x6AE0`. |
| `0x382630` | — | partly read | The frame's clear: sprites in the background colour (reads `+0x6AE0`); its draw environment (COLCLAMP 1, PRMODECONT 1, TEXA, PABE 0, FBA 0, dithering from `+0x59E0`: *Terrain lighting*). |
| `0x37D4A8` | — | read | Opens the frame's packet when `+0x6B90` is 0 (35 callers): sets it, builds the view's matrices (`+0x6B30` = `+0x6AF0` × the camera's `[+0x13E4]`, `+0x5780` the camera's, `+0x5800` = `+0x57C0` × it, `+0x58A0` the clip matrix `+0x5860` × it), then `0x364080`. |
| `0x37D9C8` | — | read | `vtable +0x2EC` (not a Ghidra function): a box against a clip matrix on VU0 (pair 174): 0 inside, 1 outside, 2 crossing. |
| `0x369778` | `gfx_draw_instance` | read | `vtable +0x304`: `gfx_draw_model` with fade 1.0, the instance's materials `+0x94` and matrix `+0x10`. |
| `0x37DD78` | `gfx_draw_model` | read | Partly: the cull, the data base (instance tail or model), scale, model flags, the material states, the passes and records (above); the matrix maths not followed. |
| `0x37DC60` | `model_vu_header` | read | A mesh's VU header: matrix and draw flags; a second matrix (`0x37DB80`), the light set when lit (`0x37DBD8`; "pose" in the first pass, corrected). |
| `0x369D88` | — | skim | `vtable +0x2F4`: multiplies a matrix by another (`0x38EDF8`) when `+0xA4` is set. |
| `0x3636E8` | `renderer_set_state` | read | The state word to GS registers (table above) and the VU program and constants by kind. |
| `0x364798` | — | read | By kind (table `0x4919B0`): kind 1 calls the program's DMA (`0x42E190`), its static block (`0x44AC80`) and 6 qwords of the view's constants (draw list `+0x69CD0 + 0x180·view`, `+0x80`); kind 3 the program `0x4357D0` and block `0x44AD40`; others not read. |
| `0x361F40` | `gs_set_alpha` | read | ALPHA_1/2 from a mode (table above). |
| `0x362088` | `gs_set_clamp` | read | CLAMP_1/2: repeat, clamp T, clamp S, both. |
| `0x3621A0` | `gs_set_test` | read | TEST_1/2: alpha test, AREF, AFAIL FB_ONLY, Z test. |
| `0x362128` | `gs_set_zbuf` | read | ZBUF_1/2 with the Z-write mask. |
| `0x362F58` | `renderer_build_lists` | read | Records in three layer groups, textures bound, packets called; the depth fog (`0x36A6C8`) after the first group; the first DMA part closed, the glow (`0x36C2D0`) and the tint (`0x38FFF0`) after the second. |
| `0x363D08` | `render_sort_key` | read | The draw order key (above). |
| `0x394A20`, `0x394B50` | — | skim, read | The state-and-texture-pair hash: find or add a record list; `0x394B50` finds a node by state, texture pair and pass, skipping nodes with a record chained after them (`+0x14`). |
| `0x3628B0` | — | read | The draw list's build (from `renderer_build_lists`): each record hashed into a node (`0x394B50`) or a new one, given its sort key; a record with `+0x1E` = 1 gets its own node, unsorted, linked after the previous record's (`+0x18`, `+0x14` = 1): the terrain's environment pass after its patch. |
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
| `0x38AEC0` | `bezier_man_flush` | read | Partly: the state, the camera-driven matrices (`+0x360`, the environment pass's, in full), the cache builds, the lists drawn in order, the queued pairs. |
| `0x38C5C0` | `bezier_draw_cached_patch` | read | One cached patch: state, DMA call, `MSCAL`; queued or drawn with its extra passes. |
| `0x38C970` | — | skim | A mixed-LOD patch (kind 2). |
| `0x3742E0` | — | read | Builds a patch's caches (4 callers): a slot of its level, positions (`0x373CC0`), UVs (`0x373DD8`), lightmap UVs (`0x373F80`), the record (patch, flags) and the patch's `+0x1A6`+; with the last argument set, a normal-cache slot (`0x374058`, record `+8`). |
| `0x374058` | — | read | A patch's normals for the environment pass: ∂P/∂v (tables `+0x310` × `+0x190`), then ∂P/∂u (`+0x190` × `+0x310`), n = ∂P/∂u × ∂P/∂v normalised, 12 bytes a vertex. |
| `0x38CCB8` | `bezier_draw_env_pass` | read | The terrain's environment pass (patch flags 0x20, 0x40): texture `+0x1A4` (else `gfx+0x10A8`, `spec`), the normals and the matrix `+0x360` unpacked, entry 8 + clipped, ALPHA_2 2 or 17; a record chained to the patch's (`+0x1E` = 1). |
| `0x38CF98` | `bezier_draw_shadow_pass` | read | The terrain's shadow pass: per shadow touching the patch, its texture and texture matrix, entry 6 + clipped. |
| `0x38C558` | `bezier_patch_shadow_mask` | read | The patch's box (`+0x158`–`+0x16C`) to `gfx_shadows_touching_box`. |
| `0x38C2D8` | — | read | A cached patch's DMA block (cache base + slot × 0x100, `RET` at the end): STMOD 0, STROW (0, 0, 1, 1), STMASK 0x40404040 and the positions (V3-32, w = 1) to +0; STMASK 0x50505050 and the UVs (V2-32, z = w = 1) to +64; the lightmap UVs the same to +128. |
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
| `0x391800`, `0x391B00`, `0x392458` | `font_draw`, `font_measure`, `font_draw_centred` | read | Drawing (with the drop shadow), measuring, centring a string: [ui.md](ui.md), *Fonts*. |
| `0x391980`, `0x391D40` | — | skim | Companions of `font_draw` and `font_measure` (not followed; perhaps for 16-bit strings). |
| `0x3912D8`, `0x391598` | `font_load_glyphs`, `font_upload_atlas` | read | The glyphs and the atlas: [ui.md](ui.md), *Fonts*. |
| `0x391258` | — | skim | Font loading (`font:%24s`, `Glyphs`, `FontTemp`, `FontPalTemp`). |
| `0x382280` | — | skim | The render thread (started by `gfx_init`). |

### Second pass

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x392B98` | `render_static_init` | read | The module's static initialiser: the terrain's `MSCAL` tables (above), the default render state `0x500E20`, constant matrices (`0x5043C0` clip to texture), the fog colour `0x504120`, the light-set tint `0x504210`, a random state (`0x5041E0`), the packet stack (`0x38EE50`), the sine table (`0x392940`). |
| `0x392940` | `sine_table_fill` | read | The sine table `0x5049B8`: 640 entries, sin(k × 2π/512) (`0x31BA28`), so entry k + 128 is the cosine (the snowfall's gusts). |
| `0x37D298` | `gfx_add_shadow` | read | vtable `+0x21C`: a 0xA0-byte shadow record (centre, clip matrix, texture matrix, 1.0, texture) at `gfx+0x13F0`. |
| `0x37DAC8` | `gfx_shadows_touching_box` | read | A bit per shadow record whose clip matrix doesn't put the box wholly outside (vtable `+0x2EC`). |
| `0x37DB80` | `model_vu_matrix2` | read | `UNPACK` of a second 4 × 4 to TOPS + 5. |
| `0x37DBD8` | `model_vu_lightset` | read | `UNPACK` of three qwords to TOPS + 9 and the ten-qword light set to TOPS + 15. |
| `0x37DA20`, `0x37DA80` | — | skim | A point through the view clip matrix (`gfx+0x58A0`) with the divide and the screen scale (`+0x58E0`, `+0x58F0`); the same without. |
| `0x369EF0` | `fog_build_clut` | read | The fog's depth indices and its 256-entry CLUT by mode, rebuilt only on change. |
| `0x36A528` | — | skim | Sends the fog CLUT to GS memory. |
| `0x36A668` | `fog_copy_settings` | read | The fog globals (`[gp+0x1254]`–`[gp+0x1260]`, `0x504120`) into a view's settings. |
| `0x36A6C8` | `fog_draw_view` | read | One view's depth fog: settings, CLUT, GS memory for it, the depth-to-alpha copies, the apply. |
| `0x36A960` | `fog_copy_depth_to_alpha` | read | The Z buffer's bits 8–15 into the frame's alpha, through 16-bit views of both, in 8-pixel sprites offset by 8. |
| `0x36AC98` | `fog_apply` | read | The frame drawn over itself through the CLUT at Z 0xFFFF, ZTST GREATER: fog + (pixel − fog) × visibility where the depth lies past Z 0xFFFF. |
| `0x36B128` | — | skim | A full-screen pass like the glow's (width and height from vtable `+0x54`, `+0x5C`); no callers. |
| `0x36B518`, `0x36BED8` | — | skim | The glow's shrink and add-back passes. |
| `0x36BCC8` | `glow_threshold` | read | The glow buffer less the threshold, × FIX (a flat sprite, ALPHA (Cd − Cs)·FIX). |
| `0x36C280` | — | skim | The glow globals into a view's settings (the override). |
| `0x36C2D0` | `glow_draw_view` | read | One view's light glow: shrink, threshold, three halvings added back, registers restored. |
| `0x38FFA8` | `tint_copy_settings` | read | The tint globals `[gp+0x150C]`–`[gp+0x1520]` into a view's settings. |
| `0x38FFF0` | `tint_draw_view` | read | One view's screen tint, skipped at (1, 1, 1, 0, 0, 0). |
| `0x390138` | `tint_apply` | read | The frame × (v0, v1, v2) as a modulated texture, then + (v3, v4, v5) additive. |
| `0x3907B0` | `lightning_tick` | read | Random strikes (chance (weather value 10)²), the flash's phases and colours. |
| `0x390A18`, `0x390A48`, `0x390A70` | — | read | Start a flash (its distance, the thunder's countdown); the thunder's moment; the flash's quad (*Lightning*). |
| `0x390770` | — | skim | A toggle's method (`[gp+0x13E8]`, `[gp+0x13F0]`, vtable `+0x84`); not read. |
| `0x38D1E0` | `bezier_draw_sparkles` | read | Sparkles on a flagged patch: count from its size and the Surface setting, its coefficients and the sparkle matrix to kind-4 pair 652. |
| `0x38D4B8` | `sparkles_draw_all` | read | The sparkles' state (layer 4, kind 4, `gltr`, mode 21, ATST GREATER 92, GEQUAL, no Z writes) and `bezier_draw_sparkles` over the all-8 and mixed lists. |
| `0x3822A0` | `render_thread_loop` | read | The render thread's loop: swap and clear, send the first part, the after-frame callback, the second part. |
| `0x382100`, `0x382138` | `render_vblank_handler` | read | Vertical blank: count, and after `+0x5AB8` blanks of a finished frame, wake the thread to swap. |
| `0x382190`, `0x3821C8` | `render_vif1_handler` | read | VIF1 transfer end: first part done (1 → 2, wake the thread) or second (3 → 4). |
| `0x382220`, `0x382270` | — | read | Whether the next packet buffer is free (marks it taken); whether the thread is idle. |
| `0x377550` | `gfx_end_frame` | read | vtable `+0xA4`: `renderer_build_lists`, hand the chains to the thread, flip the packet buffers, reset the draw list, textures and state. |
| `0x3793A0` | `gfx_draw_strip` | read | vtable `+0x23C`: a strip of 0x30-byte vertices in batches of 72, kind 3, pair 599. |
| `0x38DC68` | `ui_draw_rect` | read | A rectangle (x, y, w, h) as four vertices to `gfx_draw_strip`. |
| `0x37A150` | `gfx_draw_character` | read | vtable `+0x31C`: a rider's model: light set, material states, bone matrices, chunks, morph targets, kind 6. |
| `0x396690` | `gfx_set_character_lights` | read | vtable `+0x3E4` (not a Ghidra function): render kind 6, the light set `gfx+0x6BB0` to VU 7 and `MSCAL 554` (× 255). |
| `0x386720` | `gfx_blend_bone_palette` | skim | vtable `+0x37C`: the bone palette as weighted sums of matrices. |
| `0x388E58` | `lightset_add_directional` | read | A directional light into a light set (the harmonics' constants above). |
| `0x3890A8` | `lightset_add_ambient` | read | An RGB onto the constant term. |
| `0x3890E0` | `lightset_add_scaled` | read | Another set × a colour × a scale. |
| `0x389360` | `lightset_scale` | read | All ten qwords × a float. |
| `0x389788` | `lightset_from_irradiance` | read | Clear, the default set, the given one turned to the camera. |
| `0x389808` | `lightset_add_rotated` | read | The rim lobe turned to the line of sight from the eye to a point, its alpha × a scale × 0.75 added. |
| `0x38A748` | `irradiance_get` | read | The irradiance array's record by index (clamped). |
| `0x388DB0`, `0x389070`, `0x389170`, `0x389280`, `0x3892F0`, `0x389390` | `lightset_clear`, `lightset_add_light_dir`, `lightset_add_alpha_scaled`, `lightset_add`, `lightset_scaled_copy`, `lightset_rotate` | read | Clear a set; `lightset_add_directional` with a scale of 1; the alpha × a scale added; a + b; a set × f; a set turned by a 3 × 3. |
| `0x38A080`, `0x38A168`, `0x38A1F8` | `light_spot_geometry`, `light_point_geometry`, `lightset_add_world_light` | read | A spot or point light into a set as a directional one, and its reach (*Light sets*). |
| `0x364798` (case `0x36539C`) | — | partly read | The kind-6 constants: VU 0–5, the GIF tag at 914, the environment rows at 915–917 (view 0's case read). |
| `0x31BBF0`, `0x31B918`, `0x40D600`, `0x40D348` | `math_asin`, `math_sincos`, `logf`, `expf` | read (by use) | The maths `lightset_add_rotated` and `fx_colour_brightness` call. |
| `0x38A770`, `0x38A7A0` | — | skim | An irradiance record by name (`strcmp`). |
| `0x388C68` | — | skim | vtable `+0x3BC` (from `0x228C00`): thread and semaphore calls; not read. |
| `0x392868`, `0x3928E0`, `0x392938` | `machine_lights_clear`, `machine_lights_add`, — | read | The machine's light list (`+0xD30`): clear, add a light, set `+0xA4`. |
| `0x369C58`, `0x369C78`, `0x369C88`, `0x369CB0`, `0x369D58` | `gfx_delete_later`, —, `gfx_delete_queue_add`, `gfx_delete_queue_step`, `gfx_delete_queue_flush` | read | Deferred deletes: objects queued on one of four frame lists (`0x53A540`, `[gp+0x2B18]`) and destroyed four frames later (vtable `+0xC`, 3); vtable `+0x26C`; all at once on leaving the race. |
| `0x365908`–`0x365D98` (8) | — | skim | The GS memory pools: 0x1C-byte blocks (flags, size, owner, neighbours), allocate and split, list upkeep, per-frame scratch from `renderer_build_lists`. |
| `0x365EA0` | `gsmem_free` | read | Frees a block, clears its texture's addresses, merges free neighbours. |
| `0x366010`–`0x3664B8` (6) | — | skim | More of the pools: allocation by size and alignment for `0x3667A8`, pool resets. |
| `0x3668F8` | — | skim | Frees a texture's GS memory. |
| `0x366AA8`–`0x366BA8` (4) | — | skim | The texture manager: constructor (from `gfx_init`), pool reset on a video mode change, an accessor. |
| `0x366C90`, `0x366CF8` | — | skim | Texture record helpers (allocate, clear). |
| `0x366D88`–`0x366EA0` (6) | — | skim | Texture record helpers; free all (from shutdown); the frame's reset (`0x366E98`); the mode's buffers. |
| `0x367628`–`0x367FB8` (9) | — | skim | Texture methods' workers: free, free memory (`+0x194`), `LockTex` render targets (`+0x1A4`), begin and end drawing into one (`+0x1AC`, `+0x1BC`), `+0x18C`; `0x367C00` after a pass that borrowed GS memory (5 callers); uploads for `tex_bind_pair` (`0x367C38`, `0x367FB8`). |
| `0x368B60`, `0x368BF8` | — | skim | Release a texture; from `0x37CBD0`. |
| `0x368C78`, `0x37C708` | `tex_set_function`, `gfx_tex_set_function` | read | A texture's TEX0 TFX (bits 35–36) set to an argument (the texture manager `gfx+0x18F4`'s record); `gfx_draw_character` gives each part 3, HIGHLIGHT2. |
| `0x368CC0` | — | read | The base graphics manager's constructor (vtable `0x4932C0`): the state stack (`gfx+0xE84`) and the default state `0x500E20` (above). |
| `0x3690A0` | — | skim | Its destructor. |
| `0x3690D8`, `0x369158` | — | skim | vtable `+0x1FC`; from the front end (`0x19EDB8`). |
| `0x369190` | — | skim | A model's textures by name (from `charmodel_fixup`, `0x30D8F8`; vtable `+0x174`). |
| `0x369358`, `0x369368`, `0x3693A8`, `0x369540` | — | skim | Model helpers: `BlendedMatrixHistory` (allocate, fill). |
| `0x3696F0` | — | skim | vtable `+0x9C`: waits on the renderer (thread library calls). |
| `0x3697C0`, `0x369B10` | — | skim | The base class's `+0x244`, `+0x25C`. |
| `0x369AB8`–`0x369AE8` (3) | — | skim | A stub; wrappers of vtable `+0x3CC`, `+0x3C4` from the modes' enter and leave. |
| `0x369E78`, `0x369EA8` | — | skim | Bit interleaving: a byte's bits spread; the Morton code of two 16-bit values. |
| `0x36C9C0`, `0x36CAE8` | — | skim | Particle emitter block setters. |
| `0x36CA38` | `emitter_place` | read | `(block, centre, a, b)`: the emitting parallelogram centre ± a ± b in the world (`+0xB0` the corner centre − 3 (a + b), `+0xC0`, `+0xD0` the edges 2a, 2b); the sparks' ([effects.md](effects.md)). |
| `0x36CD30` | `emitter_velocities` | read | `(block, v, s1, s2, s3)`, all ÷ the time scale: `+0x80`–`+0xA0` the spreads, `+0x70` v − 1.5 (s1 + s2 + s3). |
| `0x36FB58`, `0x370298` | — | skim | Particle emitter class (vtable `0x492AD0`): constructor helper, destructor. |
| `0x3705E8`–`0x3708A0` (7), `0x370DF8`, `0x370E58` | — | skim | Dynamic emitter data classes (`DynEmitterData Positions`, `Velocities`; vtables `0x492A74`–`0x492AB4`). |
| `0x370FF8`–`0x371140` (5) | — | skim | `mEmitter` (0x210 bytes) and its data (`DynEmitterData Colours`): constructors, the slides' emitters. |
| `0x371480` | — | skim | A GS-to-memory transfer of a rectangle (the lens effects' depth read, the frame swap). |
| `0x371850`, `0x371918` | — | skim | Packet-stack copies (from `0x38F258`, `0x38F288`). |
| `0x371AD8`, `0x371CD8`, `0x371E88` | — | skim | Classes with vtables `0x492020`–`0x492060` (from `0x383358`; two with no callers); not read. |
| `0x372040`–`0x3721A0` (4), `0x372208`, `0x3725E0` | — | skim | `VisualEffectsMan` toggles (vtables `0x4929A8`, `0x4929D8`); `0x372208` draws through vtable `+0x23C` and `+0x24C`. |
| `0x372670` | — | skim | The vertex caches' object (from `bezier_man_construct`). |
| `0x373310`–`0x374058` (6) | — | skim | The Bézier vertex caches: per level, a patch's grid evaluated into its cache block (`0x373CC0`–`0x374058` from `0x3742E0`); `0x373510` from the manager's `0x38ACA8`. |
| `0x3745C8`–`0x374678` (3) | — | skim | The flush's cache upkeep. |
| `0x3747D0`, `0x3747E8` | — | skim | The Bézier manager's base constructor (vtable `0x493190`) and destructor. |
| `0x375438`, `0x375458` | — | skim | A rider's shadow object: constructor (from `rider_construct`), destructor (frees its texture). |
| `0x375528`, `0x375540` | — | skim | A toggle's constructor (from `vfx_man_construct`) and a stub. |
| `0x375DA8` | — | skim | vtable `+0x1C`: shutdown (threads, semaphores, packets, textures). |
| `0x375E38`, `0x375FA8` | — | read, skim | vtable `+0x3DC`, `+0x3D4`: find a mode of the table by size, display, frame and Z depth (32-bit frame → PSM 0, 24 → 1, 16 → 2) and set it. |
| `0x3760A0`, `0x3760B8` | — | skim, read | vtable `+0x34` (a view record, `+0x59CC` + 0xA4·i); `+0x44`: 512 × 512, 24-bit display, **32-bit frame** (PSMCT32), 24-bit Z, through `+0x3D4`. |
| `0x3760F8` | `gfx_push_view` | read | vtable `+0xAC`: the view's matrices, viewport and projection saved on the view stack. |
| `0x3762A8`, `0x364650` | — | skim | vtable `+0xB4`: pop the view; the viewport's GS registers. |
| `0x376478`, `0x3765B0` | — | skim | The viewport's matrices; vtable `+0xBC`: set the viewport. |
| `0x3766D0`, `0x376750`, `0x376768` | — | skim | vtable `+0xE4`, `+0xEC`, `+0xF4`: the view's rectangle and its floats for `rider_lod` and the lens effects. |
| `0x376DB8` | `gfx_depth_pull` | read | vtable `+0xDC` (from `rider_draw`): the screen-depth difference of moving a point the given distance toward the camera, added to the Z offset (`+0x58F8`, `+0x5858`; base 8388467.5 for 24-bit Z, 32767.5 for 16-bit). `rider_draw` calls it at the rider's place before the model and at `0x4FEB20` after, both with a distance of 0.0 (`$f12` from `$f20`, cleared at `0x1224BC`): the riders aren't pulled at all. |
| `0x376F98` | — | skim | vtable `+0xD4`: the camera's view: view, clip and guard-band matrices (12 callers, the GameModule's draw among them). |
| `0x377490`, `0x377520` | — | skim | vtable `+0x144`, `+0x14C`: the screen window's mode, all five values. |
| `0x364080` | — | skim | Opens the frame's packets (from `0x37D4A8`): the frame's GS set-up. |
| `0x377CE0` | `renderer_billboards` | read | Vtable `+0x27C`: n turned quads round a centre, half-sizes and two (S, T) corners, a flat colour (its first word the alpha), a GIF packet of PRIM 0x54 and a draw record each call ([effects.md](effects.md), *Screen splashes*). |
| `0x378348` | `gfx_draw_glyphs` | read | vtable `+0x284`: glyph sprites ([ui.md](ui.md), *Fonts*). |
| `0x378B68` | — | skim | vtable `+0x28C`: glyph sprites for `0x391980` (not followed). |
| `0x379710` | — | skim | vtable `+0x244` (from the UI's `0x3A3548`). |
| `0x379DA0` | `gfx_strip_begin` | read | `(gfx, n)`: kind 3, a packet for an n-vertex strip (GIF tag PRIM 0x5C, or 0x4C without a texture; `MSCAL` pair 599, 598 under the one-shot `[gp+0x12A8]`), returning where the caller writes the 0x30-byte vertices; from `fx_boost_streamer_draw` ([effects.md](effects.md)). |
| `0x379F70` | — | skim | Closes the strip `gfx_strip_begin` opened (its draw record). |
| `0x37B088` | `gfx_draw_character_flat` | read | vtable `+0x324`: a part's flag-1 meshes in a flat colour into the shadow texture (from `model_draw_flat` `0x310670`). |
| `0x37B590` | — | skim | vtable `+0x32C` (from `rider_shadow`; not a Ghidra function): part of drawing into the shadow texture, not read. |
| `0x37B780`, `0x37B878` | — | skim | The video mode table: fill, pick. |
| `0x37BCD8`–`0x37D278` (21) | — | skim | `gfx_init`'s helpers (`0x37BCD8`, `0x37C0B0`, `0x37C260`) and the texture methods: `+0x164` begin loading, `+0x174` load by name, `+0x184` (`unpack`), `+0x194` free, `+0x1A4` render target, `+0x1AC`, `+0x1DC`–`+0x1EC` the transition's screen capture, `+0x3C4`, `+0x3CC`. |
| `0x37D340`–`0x37D478` (3) | — | skim | vtable `+0x1BC` (the shadow's), `+0x1C4`, `+0x1CC` (from `hud_setup`). |
| `0x37D728`, `0x37D860` | — | read | vtable `+0x2DC`: a point's clip codes (x and y against the viewport's edges `+0x6B70`–`+0x6B84`, z against `+0x6B78`, `+0x6B88`, w < 0 flips them; 0 on screen); `+0x2E4`: its frame pixel from the top left, truncated to whole pixels, and its Z held to 0–0xFFFFFF (through `0x37DA20`, the clip matrix `+0x58A0` with the point's w). For the sun, the glows, the halos and the billboards. |
| `0x37FEC0` | — | skim | vtable `+0x30C` (script objects, the crowd); not read. |
| `0x380E50`, `0x381230` | `gfx_snow_draw`, `gfx_snow_haze_draw` | read | vtable `+0x2AC`, `+0x2B4`: a snow box's flakes, kind 5, `MSCAL` 0 or 129 ([effects.md](effects.md), *Snowfall*). |
| `0x381610`, `0x383560` | — | skim | vtable `+0x24C`: a grid mesh drawn (11 callers: the avalanche, the WorldPainter's debug view, …); its 5000-byte worker. |
| `0x381A50`, `0x381CB0` | — | skim | vtable `+0x25C` (from script objects); `+0x2BC` (no callers). |
| `0x3832C0`, `0x383358` | — | skim | Not read (`0x3832C0` has no callers). |
| `0x3848E8`–`0x384BF8` (5) | — | skim | The grid mesh draw's helpers. |
| `0x384C88`–`0x385C78` (14) | — | skim | `cPS2GridMesh` (`GridMeshMem`, vtable `0x492B78`): constructor, destructor, methods, its draw through `model_vu_header` (`0x385760`, kind 3). |
| `0x386138` | — | skim | Destroys a linked list of objects (vtable `+0xC`, 3); no callers. |
| `0x386190` | `gfx_apply_view_settings` | read | vtable `+0x39C`: the fog, tint and glow globals into a view's settings. |
| `0x3861D8` | `gfx_add_view` | read | vtable `+0x3A4`: a view's projection (`gfx+0x6AF0`, four qwords, to `+0x5930` + 0x40·v) and rectangle (`+0x5900` to `+0x59B0` + 8·v); the view count. |
| `0x386230` | `gfx_set_after_frame` | read | vtable `+0x3AC`: the after-frame callback. |
| `0x3869C8` | `trail_draw` | read | vtable `+0x2CC`: the board trails' five passes (above, *The board trails*). |
| `0x386860`, `0x386920` | — | read | Each trail's strip pair to `trail_draw_pair`, flat with no fade or textured with the trail's fade. |
| `0x387A10` | `trail_draw_pair` | read | Two strips' sections in batches of 36 to the kind-3 program's pair 1857 (or 1856), PRIM 4 or 0x5C. |
| `0x386840` | — | skim | vtable `+0x3B4`. |
| `0x387F08` | `wake_strips_draw` | read | vtable `+0x2D4`, from `fx_wake_draw` `(lines, n, head, ring, count, fade start, fade step)`: kind 3; for each pair of neighbouring lines `wake_strip_pair`; one draw record in the state the caller pushed ([effects.md](effects.md), *The board's wake*). |
| `0x388130` | `wake_strip_pair` | read | Two lines' vertices from the head round the ring, at most 36 a batch (the wrap split in two uploads, the batches overlapping by one), each behind a GIF tag of PRIM 0x5C with the batch's fade start and step, to the kind-3 program's pair 1857 (1856 after a reset of `[0x4A3D48]`), as `trail_draw_pair`. |
| `0x388540` | — | skim | vtable `+0x1D4`: a texel sampler (`fx_patch_colour_sample`). |
| `0x38A900`, `0x38A960` | — | skim | Frees the irradiance arrays; `LightMan`'s base (stores `[gp+0x2B1C]`). |
| `0x38AA00`, `0x38AC48`, `0x38ACA8` | — | skim | The Bézier manager's destructor and cache freeing; a method (`0x373510`). |
| `0x38C0E0` | — | skim | Draws through vtable `+0x24C` (no callers): a debug view. |
| `0x38D188`, `0x38D1B0` | — | skim | From `bezier_man_init`; frees a cache. |
| `0x38DD50`–`0x38E8E0` (9) | — | skim | More 2D shapes for the UI (textured and rotated quads) through `gfx_draw_strip`. |
| `0x38E9C8`, `0x38EDF8` | — | skim | The `Plants` toggle (probably): a swaying matrix at `0x504780` from sines of the clock (constants `[gp+0x1370]`–`[gp+0x1394]`); instances with `+0x92` bit 0 drawn through it (vtable `+0x2F4`). |
| `0x38EE50`, `0x38F048`–`0x38F0E8` (3), `0x38F1F8`–`0x38F300` (5) | — | skim | The packet stack (`[gp+0x139C]`): reset, push, pop, copy. |
| `0x38F348`, `0x38F350` | — | skim | A toggle's stub and draw (the WorldPainter's debug view, `0x2BB3E0`). |
| `0x38F370`–`0x38FCE8` (6) | — | skim | Pixel swizzles between 32-bit and 8- or 4-bit layouts (tables `0x44B5E0`–`0x44BD60`), for `TempTex`. |
| `0x390EB0`–`0x391048` (4) | — | skim | VU0: its microcode sent (from `gfx_init`); a 16-qword call (`VCALLMSR`) and its results read back (from `0x3276C8`). |
| `0x391058` | — | skim | No callers; not read. |
| `0x391138` | `font_new` | read | A font's defaults, then its load ([ui.md](ui.md), *Fonts*). |
| `0x391210`, `0x391538` | — | skim | Free a font, free its textures. |
| `0x391F80` | `font_wrap` | read | A string's first line that fits a width ([ui.md](ui.md), *Fonts*). |
| `0x391798`, `0x3921D0` | — | skim | Formatted text (`vsprintf`, then `0x391800`); a text helper for the HUD and the front end. |
| `0x3924D0`–`0x3927B0` (7) | — | skim | Text helpers: draw or measure centred or localised strings (`0x318EE8`), glyph widths. |
| `0x392B58` | — | skim | An empty variadic print. |
| `0x393AF8`–`0x393F10` (15) | — | skim | The base class's stubs and small methods (vtable `0x4932C0`): store two ints as floats (`+0x64`), read them back (`+0x6C`, `+0x74`), empty slots. |
| `0x3ABB98` | `world_model_link_mscal` | read | (streaming area) A model's mesh chains relocated, `MSCAL 1102`/`1113` written into each packet's last VIF word, snippets spliced for flagged meshes. |
| `0x3ABDF8` | `world_instance_link` | read | (streaming area) An instance's model pointer, `+0x94` the model's materials, `+0x88` its scripts entry, flags `+0x08` = the entry word's high half in both halves, ORed with 2; then its chains. |
| `0x3ABEA8` | `world_instance_link_meshes` | read | The tail made a pointer (`+0x98`), then one chain per mesh of each object, in order. |
| `0x3AC058` | `world_instance_link_chain` | read | One mesh's chain: geometry `ref`s by the model's data base, colour `ref`s by the tail, `MSCAL` into each colour packet; the scratchpad-flagged groups (above, *Which VU1 entry draws what*). |
| `0x3535D8` | `skybox_draw` | read | (script-objects area) The sky instance at the camera on layer 0, no Z (above). |
| `0x353588`, `0x3535B0` | `skybox_new`, — | read | (script-objects area) The SkyBox: vtable `0x48E978`, no location, no instance; its destructor. |
| `0x3537B8` | `skybox_set_location` | read | The location's first instance as the sky (none without instances). |
| `0x353860` | `skybox_clear` | read | No sky: instance none, location −1. |
