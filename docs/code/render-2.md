# The renderer, second pass: the GS layer, GS memory, textures, emitters, grid meshes and the graphics manager's methods

The functions in `0x3618F8`–`0x397000` that [render.md](render.md), [scripts.md](scripts.md) and [ui.md](ui.md) left skimmed (round of 2026-10-12), read as PLAN.md §4 asks: decompiled or disassembled, constants and gp words resolved, callers found with `code-calls`/`code-refs`. render.md's prose stays the reference for what is drawn and how it blends; this doc adds what each remaining function does, class by class. Sony's DMA and interrupt calls (`0x4236xx`, `0x424xxx`) are identified, not read.

## The GS layer (`0x3618F8`–`0x364800`)

The graphics manager's interrupt plumbing, the draw list's packet helpers and its per-frame reset. `gfx_irq_init` (from `gfx_init`) installs two interrupt handlers through the kernel (`AddIntcHandler`, cause 5 = VIF1 and 7 = VU1), each saving and restoring the 32 FPU registers around its body: the VIF1 one cancels a VIF1 stall (`VIF1_FBRST` STC when `VIF1_STAT` bit 10, the i-bit interrupt) and counts it at `0x505458` (read by nothing `code-refs` finds), the VU1 one does nothing. (The render thread's own VIF1 end handler is `0x3821C8`, render.md, *The frame*.)

**The draw list's GS packets.** A small writer `{count, write pointer, start}` collects A+D register pairs (`gs_set_alpha`, `gs_set_clamp`, `gs_set_zbuf`, `gs_set_test`, `gs_set_scissor`); `gs_regs_close` (`0x362270`) closes it one of three ways: 0, as a subroutine in the static buffer `0x505480` (DMA `ret`, VIF `DIRECT`, a GIF tag NLOOP = count, EOP, A+D) with a `call` to it written into the caller's chain; 1, in place (DMA `cnt`, `DIRECT`, the GIF tag): what `renderer_set_state` uses; 2, in place as `UNPACK V4-32` to VU1 address 0x3F2 (the registers go to VU memory for a program to kick). `dma_chain_link` (`0x362440`) links packets: the first is kept (`+0x0C`), each next is joined by a DMA `next` tag written over the end of the last (`+0x10`).

**The draw list's set-up** (`draw_list_init`, `0x362480`, from `gfx_init`): resets the frame (`draw_list_reset`) and builds the three prebuilt states `gfx_draw_model` uses with draw flag 0x800 (render.md, *Material state*), from the default state with CLAMP_2 both ways, kind 3, depth key 0, ZTST GEQUAL: **`+0x57488`** opaque, no alpha test, AREF 20, ALPHA_1 1, ALPHA_2 17; **`+0x5748C`** the same with ALPHA_2 2; **`+0x57490`** alpha-tested (bucket 1), ATST GREATER 92, ALPHA_1 5, ALPHA_2 3. States live in the table at `+0x51484` (0x18 bytes each, count `+0x51480`); `+0x57484` keeps the count of these permanent ones, which every frame's reset returns to. **`draw_list_reset`** (`0x362790`, also each frame from `gfx_end_frame`): record count 0, `+0x57494` 0, the state table back to the permanent ones, the two 0x400-byte hash tables (`+0x674A0`, `+0x678A0`) zeroed through the scratchpad (their cache lines invalidated, the scratchpad's first 0x400 bytes cleared, `scratch_store` twice), `+0x67CA4` (the sort's count) 0, the last state sent (`+0x69CA8`) = the default state, the view and scissor indices (`+0x69CC0`, `+0x69CC4`) −1, the view and scissor counts (`+0x69CC8`, `+0x6AED0`) 0.

**Views and scissors.** `draw_list_find_view` (`0x364080`, from `0x37D4A8` when the frame's packet opens; render.md has it as the frame's GS set-up, corrected): the 0x180-byte view block `0x37D4A8` built (matrices and the screen transform) is compared with each stored block (`+0x69CD0` + 0x180·i) over its last ten qwords (`+0xE0`–`+0x17F`), float by float; a match becomes the current view (`+0x69CC0`), else the block is appended and becomes current. So views drawn again with the same camera share one constant block, which `0x364798` sends per kind. `draw_list_find_scissor` (`0x364650`, from `0x3762A8` and `render_set_viewport`): the same for a rectangle of four i16 (`+0x6AED4` + 8·i, count `+0x6AED0`), current at `+0x69CC4`: the state's scissor index. `gs_set_scissor` (`0x361EA0`) writes SCISSOR_1 and SCISSOR_2 as x … x + w − 1, y … y + h − 1.

**The sort** (`draw_list_radix_sort`, `0x363B18`, from `renderer_build_lists`): an LSD radix sort, four passes of 8 bits, of the (key, record) pairs at `+0x67CA8` (count `+0x67CA4`), ping-ponging with the buffer `0x505570` (four passes leave the result in place), its 4 × 256 counts in packet-stack memory: stable and ascending.

**A group's start** (`gs_group_reset`, `0x363E28`, at the start of each of `renderer_build_lists`' three layer groups): a VIF `FLUSHE`, the VU constants of the default state's kind (`0x364798`, kind 0), and both contexts' registers from the default state (`0x500E20`) through `gs_regs_close` mode 1. **The second context's set-up reads the wrong bits** (checked in the disassembly, `0x364004`–`0x364048`): ZBUF_2's mask from word 1 bit 23 (the ZTST's low bit, not bit 22), TEST_2's ZTST from bits 25–26 and ATST from bits 22–23, where `renderer_set_state` uses 22, 23–24 and 20–21 for both contexts. With the default state that leaves context 2 with Z writes off, ZTST GREATER (0 in the game's mapping) and ATST LEQUAL until a record's state differs from the last one sent in those fields (`renderer_set_state` compares with `+0x69CA8`, which this doesn't update: it resends ZBUF only when bit 22 changes, TEST when ZTST, ATST or AREF change). Every context-2 draw is a second pass over the pixels its first pass has just drawn at the same depth, so no difference is expected on screen; not checked in PCSX2.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3618F8` | `gfx_irq_install` | read | Installs the VIF1 (cause 5, `0x361E08`) and VU1 (cause 7, `0x361E70`) handlers through `irq_add_intc`. |
| `0x361948` | `gfx_irq_remove` | read | Removes both handlers (`irq_remove_intc`, 5 and 7). |
| `0x361980` | `gfx_irq_init` | read | From `gfx_init`: the 16 INTC handler ids (`+0x00`) and 16 DMAC ids (`+0x40`) set to −1, `0x361A28`, then `gfx_irq_install`. |
| `0x361A08` | — | read | From the shutdown (`0x375DA8`): `gfx_irq_remove`. |
| `0x361A28` | — | read | Clears three word pairs at `+0x80`–`+0x94`. |
| `0x361A58` | — | read | Empty (`jr ra`), from `gfx_end_frame`. |
| `0x361A60` | `irq_add_intc` | read | `(obj, cause, handler, arg)`: `DisableIntc`, `AddIntcHandler`, the id kept at `obj + 4·cause`, `EnableIntc`. |
| `0x361AD0` | `irq_remove_intc` | read | `DisableIntc`, the id taken and set to −1, `RemoveIntcHandler`. |
| `0x361B20`, `0x361B90` | `irq_add_dmac`, `irq_remove_dmac` | read | The same for DMAC handlers (ids at `+0x40`); no callers. |
| `0x361BE8`, `0x361CF8` | `fpu_save`, `fpu_restore` | read | Store and load `$f0`–`$f31` (a 0x100-byte buffer) for the interrupt handlers. |
| `0x361E08` | `gfx_vif1_irq` | read | VIF1 interrupt: FPU saved; with `VIF1_STAT` bit 10 set, `VIF1_FBRST` = 8 (cancel the stall); counts `0x505458`; FPU restored; `SYNC`, `EI`, returns 1. |
| `0x361E70` | `gfx_vu1_irq` | read | VU1 interrupt: FPU saved and restored only. |
| `0x361EA0` | `gs_set_scissor` | read | `(writer, x, w, y, h)`: SCISSOR_1 (0x40) and SCISSOR_2 (0x41) = (x, x + w − 1, y, y + h − 1); from `renderer_set_state`. |
| `0x362270` | `gs_regs_close` | read | Closes a register writer: mode 0 into `0x505480` as a `ret` subroutine, a `call` to it written to the caller's chain; 1 a `cnt` + `DIRECT` in place; 2 a `cnt` + `UNPACK V4-32` to VU 0x3F2 (count + 1 qwords). Each with a GIF tag NLOOP = count, EOP, A+D. |
| `0x362440` | `dma_chain_link` | read | `(list, first, last)`: the first packet is remembered, later ones joined by a DMA `next` to `first` written over the previous `last`. 5 callers (the list build, the model draw, the Bézier flush). |
| `0x362480` | `draw_list_init` | read | The three permanent states (above), after `draw_list_reset`. |
| `0x362790` | `draw_list_reset` | read | The frame's reset (above). |
| `0x363B18` | `draw_list_radix_sort` | read | The four-pass radix sort (above). |
| `0x363E28` | `gs_group_reset` | read | `FLUSHE`, kind-0 constants, both contexts' registers from the default state, with context 2's bit slip (above). |
| `0x364080` | `draw_list_find_view` | read | Find or add the current view block (above). |
| `0x364650` | `draw_list_find_scissor` | read | Find or add the current scissor rectangle (above). |

## GS memory and the texture manager (`0x365908`–`0x368C00`)

The texture manager (`gfx+0x18F4`, 0x6740 bytes, built by `0x366AB0` from `gfx_init`): `+0x00` the count of fixed records, `+0x04` of dynamic ones, `+0x08` 2,000 record pointers (slots 0–1,499 fixed, **`BTexInfo`**, given by the caller; 1,500–1,999 dynamic, **`NBTexInfo`**, from a free list at `+0x1F48`), `+0x1F4C`–`+0x1F54` the last bound textures (set to −1 after anything is freed, so the next bind re-checks), `+0x1F58` an allocation flag, `+0x1F60` and `+0x4350` the two GS-memory pools (render.md: 8-bit textures in the second), `+0x6344` the size above which an 8-bit texture is converted (below).

**A texture record** (0x58 bytes, `mem_alloc` tag `NBTexInfo`/`BTexInfo`): `+0x00` data loaded, `+0x0C` the type (render.md, *Textures*), `+0x10` the data's size, `+0x14` the size `+0x6344` is compared with, `+0x18` bits per pixel, `+0x1C` the pixels, `+0x20` the palette, `+0x24` the number of levels − 1, `+0x28` its GS block address (−1 when not resident), `+0x2C` the CLUT's, `+0x30` and `+0x34` the pool blocks holding them, `+0x38` TEX0 (TW bits 26–29, TH 30–33, PSM 20–25), `+0x40` TEX1.

**A pool** (`gsmem_pool_init` `0x365908`: base, size, the record table) is a list of 0x1C-byte blocks (291 of them at `+0x00`, the table pointer `+0x1FF0`; spare blocks on a list at `+0x23DC`): `+0x00` the GS address with bit 0 used and bit 1 locked (bit 5 also set for the mode's buffers), `+0x04` the size in bytes, `+0x08` the owner (a texture index, 0x7FFFFFFF for the frame buffers), `+0x0C`/`+0x10` the neighbours in address order (the first at `+0x23C0`), `+0x14`/`+0x18` the neighbours in a size class. Size class = ⌊log₂ size⌋ − 7 (`PLZCW`), 17 classes from 256 bytes; used blocks are kept in class lists at `+0x1FF8` by address, free ones at `+0x21D4` by size (`gsmem_class_insert` `0x365B70`, `gsmem_class_remove` `0x365D00`). The first pool covers all 4 MB of GS memory (0 to 0x400000); the second is re-made by the video mode (`0x366E08`). For a frame the block table is copied into the scratchpad and back (`gsmem_pool_to_scratch` `0x365A30`, `gsmem_pool_from_scratch` `0x365A70`, from `renderer_build_lists`).

**Allocation** (`gsmem_alloc`, `0x3667A8`; arguments the pool, the size, the owner, a second texture to spare, a frame mark, page alignment): the size is raised to a multiple of 0x2000 (a GS page) when asked and to at least 256 bytes; the smallest class with a free block big enough is searched (`gsmem_find_free` `0x3662C0`: first fit within a class, classes ascending), and while none is found one block is evicted (`gsmem_evict_one` `0x3663C0`) or, failing that, a run of blocks (`gsmem_evict_run` `0x3664B8`); the block is split to the size (`gsmem_split` `0x365D98`, the rest a new free block after it while a spare record is left) and given the owner. **Eviction** works from the per-texture records at `0x53A580` (2,000 of 8 bytes: a frame mark and a weight; reset to (−1, 0) each frame by `0x3661C0`, written by `renderer_build_lists` as it binds): a block costs nothing when its owner's mark is not after the caller's (not used this frame), else its size × the owner's weight; locked blocks and the two textures being bound are never taken. `gsmem_evict_one` frees the cheapest used block of the request's own class that is big enough; `gsmem_evict_run` slides a window along the blocks in address order (restarting past a locked block or one of the pair) and frees every used block of the cheapest run whose sizes reach the request. So textures are paged in and out of GS memory on demand by use; nothing of this is visible unless a frame binds more than GS memory holds.

**Upload.** `tex_upload_levels` (`0x367C38`, from `tex_bind_pair`) appends per level a GIF A+D packet (BITBLTBUF with the block address and a buffer width of ⌈w / 64⌉, TRXPOS 0, TRXREG w × h, TRXDIR 0), an IMAGE GIF tag and a DMA `ref` to the level's pixels, the block address advancing by the level's size rounded up to a page (in 64-byte units for PSMT8H), and TEXFLUSH after the last (EOP); levels are at least 256 bytes. Type 9 goes up as PSMT8H (DPSM 0x1B); type 10 (an 8-bit texture converted) as PSMCT32 at half the width and height; type 12 (4-bit) as PSMCT32 at w/4 × h/2 (h/2 × h/4 when square). `tex_upload_clut` (`0x367FB8`) sends the palette the same way, PSMCT32 8 × 2 for types 11 and 12, 16 × 16 for the others. Both end with `gif_path3_window` (`0x367C00`): a DMA `ref` to the static VIF packet `0x44AE00` (34 qwords: `FLUSH`, an empty GIF tag, `FLUSHA`, `MSKPATH3` off, 28 `NOP`s, `MSKPATH3` on, `FLUSH`, an empty GIF tag, `FLUSHA`), which opens PATH3 between VIF1 packets so the uploads queued on it go through.

**Render targets** (`LockTex`). `tex_register_target` (`0x367798`) registers a texture of no data (tag `LockTex`, `0x4A3A00`); `tex_target_begin` (`0x367880`) points FRAME_1 at it (its block address / 32, width / 64, its PSM), SCISSOR_1 to its size and XYOFFSET_1 so that its centre sits at (2048, 2048); `tex_target_clear` (`0x3679E0`) draws a sprite over it of a colour (A, R, G, B floats × 128, truncated, Q 1.0) at Z 1 and then sets SCISSOR_1 **one pixel inside each edge**, so whatever is drawn after leaves a border of the clear colour (the riders' shadow texture, clamped, fades to it). A texture's data is replaced by `tex_update_data` (`0x3677E8`), which drops its GS copy (`tex_release` `0x368B60`) so the next bind uploads it again.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x365908` | `gsmem_pool_init` | read | `(pool, base, size, records)`: one free block of all of it, the other 290 records spare, the class lists emptied; `+0x23E8` the texture table (for the owners). |
| `0x365A30`, `0x365A70` | `gsmem_pool_to_scratch`, `gsmem_pool_from_scratch` | read | The block table (0x1FF0 bytes) written back and copied into the scratchpad, `+0x1FF0` pointed there; and the reverse. |
| `0x365AB0` | `gsmem_take_record` | read | Pops a spare block record (`+0x23DC`), returns it. |
| `0x365AD0` | `gsmem_release_record` | read | Unlinks a block from its address neighbours and pushes it on the spare list. |
| `0x365B70` | `gsmem_class_insert` | read | Into its class list: used by address, free by size. |
| `0x365D00` | `gsmem_class_remove` | read | Out of its class list. |
| `0x365D98` | `gsmem_split` | read | Marks a block used at a size, splitting the rest off as a free block when a spare record is left. |
| `0x366010` | `gsmem_free_unlocked` | read | Frees every used block that isn't locked (address order). |
| `0x3660E0` | `gsmem_free_all` | read | Frees every used block, unlocking the locked ones. |
| `0x3661C0` | `tex_use_reset` | read | The 2,000 use records at `0x53A580` set to (−1, 0), through the scratchpad (filled with that pattern, `scratch_store` in chunks). |
| `0x3662C0` | `gsmem_find_free` | read | A free block of at least the size, by class. |
| `0x3663C0` | `gsmem_evict_one` | read | Frees the cheapest used block of the size's class (above); false when none. |
| `0x3664B8` | `gsmem_evict_run` | read | Frees the cheapest run of blocks covering the size (above). |
| `0x3667A8` | `gsmem_alloc` | read | Allocation with eviction (above); 6 callers. |
| `0x3668F8` | `tex_free_gs` | read | Frees a texture's pixel and CLUT blocks (`+0x30`, `+0x34`) in a pool. |
| `0x366958` | `tex_convert_8bit` | read | From `tex_register` for a type-9 texture whose `+0x14` exceeds `+0x6344` (and the caller's flag clear): each level copied to a temporary buffer (`TempTex`) and swizzled back in place (`0x38FCE8`), the type set to 10 (uploaded as 32-bit, above). |
| `0x366AA8` | `texmgr_set_alloc_flag` | read | `+0x1F58` = the argument (the allocation flag `tex_convert_8bit` passes on, xor 0x100); from vtable `+0x164` and `+0x16C`. |
| `0x366AB0` | `texmgr_construct` | read | Counts 0, `0x366BA8`, the bound cache −1, the pools: 0–4 MB and 0–4 KB. |
| `0x366B40` | `texmgr_free_all` | read | From `renderer_set_video_mode`: both pools emptied (`gsmem_free_all`), the bound cache −1. |
| `0x366BA8` | `texmgr_clear_records` | read | The record slots cleared, the dynamic slots' free list built (1,500 on). |
| `0x366C18`, `0x366C90` | `texmgr_new_dynamic`, `texmgr_free_dynamic` | read | A dynamic slot taken from the list with a 0x58-byte record (`NBTexInfo`); freed and put back. |
| `0x366CF8`, `0x366DD8` | — | read | Empty loops (499 and 1,499 turns; their bodies compiled away), from `0x366E28`. |
| `0x366D28`, `0x366D88` | `texmgr_new_fixed`, `texmgr_free_fixed` | read | A record (`BTexInfo`) at a given slot; freed. |
| `0x366E08` | `texmgr_init_pool2` | read | The second pool re-made at a base and size (from `renderer_set_video_mode`). |
| `0x366E28` | `texmgr_shutdown` | read | From the shutdown: both pools' unlocked blocks freed, the bound cache −1. |
| `0x366E98` | — | read | Empty: the texture manager's frame end (from `gfx_end_frame`). |
| `0x366EA0` | `gsmem_alloc_buffer` | read | A page-aligned, locked block of the first pool (owner 0x7FFFFFFF, flags 0x22); returns its page (address >> 13). Three calls from `renderer_set_video_mode`: the frame and Z buffers. |
| `0x367628` | `tex_unlock` | read | Clears a resident texture's lock bit. |
| `0x367688` | `tex_free` | read | Frees a texture's GS blocks, its pixel and palette arrays, its record (fixed or dynamic by slot), the bound cache −1. |
| `0x367798` | `tex_register_target` | read | `tex_register` of a `LockTex` render target. |
| `0x3677E8` | `tex_update_data` | read | With its flag argument set, copies new pixels (size `+0x10`) and a new palette (4 << bpp bytes) from the caller into the record's `+0x1C` and `+0x20`; then `tex_release`, so the next bind uploads them. |
| `0x367880` | `tex_target_begin` | read | FRAME_1, SCISSOR_1, XYOFFSET_1 for drawing into a texture (above). |
| `0x3679E0` | `tex_target_clear` | read | A sprite of a colour over the target, then a scissor one pixel inside (above). |
| `0x367C00` | `gif_path3_window` | read | A `ref` to the PATH3 window packet `0x44AE00` (above); 5 callers. |
| `0x367C38` | `tex_upload_levels` | read | The levels' uploads (above). |
| `0x367FB8` | `tex_upload_clut` | read | The palette's upload (above). |
| `0x368B60` | `tex_release` | read | Frees a resident texture's GS memory (`tex_free_gs` in its pool), the bound cache −1. |
| `0x368BF8` | `tex_set_filter` | read | TEX1's MMIN (bits 6–8), MMAG (5), L (19–20) and K (32–43) set from the arguments; from `0x37CBD0`. |

## The graphics manager's methods (`0x3690A0`–`0x369EF0`, `0x393AF8`–`0x396C88`)

Two vtables: the base class's (`0x4932C0`, mostly `__pure_virtual` `0x411120` and empty slots) and `PS2GraphicsMan`'s (`0x492BD0`). GCC 2 layout: 8 bytes an entry, a this-adjust (i16) then the pointer, so "vtable `+0x1FC`" is the pointer word of the entry at `+0x1F8`. The `ui` area's `0x394108`–`0x396C68` is not UI: it is these methods, the light-instance pool, and the debug toggles' destructors and accessors. Many "functions" there are runs of one-line accessors the compiler emitted; each row says what its run holds.

**The state cache.** `+0xED8` holds a copy of a state and `+0xEE8` its two textures, compared with the current state by `gfx_state_changed` (`0x394328`, in no vtable entry `code-refs` finds); `gfx_state_invalidate` (vtable `+0x1FC`, `0x3690D8`) stores the complement of the current state's four words and textures 0x7FFF, so the next comparison differs, then calls vtable `+0x1F4` (empty). The current state (the stack at `+0xE84`, render.md) has inline setters here: ZTST/ATST/AREF, a texture slot, push (a copy 0x14 bytes up) and pop, the default state copied in, the Z-write bit (word 1 bit 22), the layer (word 2 bits 5–9), the kind (word 0 bits 6–9), word 0 bits 10–11 (not among render.md's fields; set by nothing found), and the FIX bytes (word 0 bits 12 + 8k).

**The camera matrix** (`+0x13E4` the current matrix, a stack of 0x40-byte matrices with its depth at `+0x13E0`; every change clears `+0x6B90` so the next draw rebuilds the view, render.md's `0x37D4A8`): vtable `+0xFC` push, `+0x104` pop, `+0x10C` (`gfx_camera_set_angles`, `0x3952A0`) the identity with Y and Z swapped, turned by −a about X, −b about Z and −c about Y (Rodrigues' rows about the unit axes `0x4FEB40`, `0x4FEB60`, `0x4FEB50`), each on the left, then the translation row set to (−p, 1) through it; `+0x114` set from a matrix, `+0x11C` get, `+0x124` premultiply (M = A × M, VU0 macro code), `+0x12C` identity, `+0x134` translate (the translation row = (v, 1) × M), `+0x13C` turn by an angle about an axis (Rodrigues, premultiplied).

**The plants' sway** (the `Plants` toggle; render.md had it as probably so). Each tick the toggle's tick (`plants_sway_tick`, `0x38E9C8`, the toggle's vtable word at `0x492AFC`, run by `vfx_man_tick`) builds **eight matrices at `0x504780`** (0x40 bytes each) from the frame count t (`gfx+0x5A74`, vtable `+0x394`: frames shown, raised by the frame swap `0x382630`) and the Plants Menu's values (network.md; read with `elf-words`): for k = 0…7, φ = k/8,
- the sway s = 0.035 (`gp+0x1370`) × sin(φ + t × 10 (`gp+0x1384`, an integer) / 600) + 0 (`gp+0x1374`);
- the branch b = 0.1 (`gp+0x1378`) × sin(φ × 5 (`gp+0x1390`) / 600 + sin(φ + t × 12 (`gp+0x138C`) / 600));
- the turn R about Z by 0.12 (`gp+0x137C`) × sin(φ + t × 2.8 (`gp+0x1388`) / 600) (Rodrigues' rows);
- S the identity with its Z row given (s sin d, s cos d, 1, 0), d the sway direction 0° (`gp+0x1394`, × π/180 `gp−0x26B0`; 1/600 is `gp−0x26B4`);
- the matrix: R's rows with the branch added to their z (row X's z + b sin e, row Y's z + b cos e, e the branch direction 0°, `gp+0x1398`), each row times S.

So a point at height z leans by z·s along y (the directions being 0), its x and y lift it by b·(x sin e + y cos e), and it turns a little about the vertical. **Which matrix** (`plants_sway_matrix`, `0x38EDF8`): (int)(50 (`gp+0x1380`) × √(x² + y²)) mod 8 of the instance's position (cm): effectively a hash of where it stands. **Who sways**: `gfx_draw_model` applies vtable `+0x2F4` (`gfx_apply_sway`, `0x369D88`) to instances with `+0x92` bit 0, which premultiplies the instance's matrix by the picked matrix **only while `gfx+0xA4` is set**. That word is the table `gfx+0x8C` + 4 × view record at record 6 (the player's camera), which `vfx_view_settings_apply` fills each tick from gp+0xA84 (`0x2EFF7C`–`0x2EFF8C`): **a cinematic is playing** (`fx_set_nis_playing`, effects.md; the Plants "Enable" gp+0x136C follows it too, read only by the menu). So plants sway in the cinematics only, never in play.

**The light instances** (`LightMan`'s vtable `0x492FC0`, render.md's empty setters): `+0x1C` (`lightinst_pool_init`, `0x3947E8`) allocates count + 50 words (`LightInst`) at `+0x04`, with `+0x08` the count and `+0x0C` the used ones; `+0x14` an entry's address, `+0x24` frees the array, `+0x34` empties it, `+0x3C` hands out the next index (`+0x08` + used, then used + 1), `+0x0C` the destructor (`0x38A978`); `+0x44`, `+0x6C` and the base's `+0x0C` (vtable `0x4932A8`, `0x394688`) are empty or the base's destructor.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3690A0` | `gfx_base_destruct` | read | The base class's destructor (vtable `0x4932C0`): the vtable put back, the graphics global gp+0x2B10 cleared, freed on flag bit 0. |
| `0x3690D8` | `gfx_state_invalidate` | read | vtable `+0x1FC` (above). |
| `0x369158` | `texmgr_set_names` | read | `(gfx, count, records)`: presets the texture-name cache (`+0x280`, 12 bytes each, count `+0xE80`; `texmgr_find`'s, rider.md) from a list: the front end's rider view (`rider_view_anim_setup`), after `texmgr_set_files`. |
| `0x369368` | `matrix_history_free` | read | Frees the blend-list table (`+0xF48`) and zeroes its count (`+0xF4C`); from the model load `0x30D8F8` (twice). |
| `0x3693A8` | `matrix_history_merge` | read | From `charmodel_fixup`: a skinned vertex group's blend list (count, then i16 pairs (weight in hundredths, bone)) is compared with every list kept so far (`+0xF48`, allocated on first use: 512 entries of (count, pointer) and 0x1800 bytes of lists, `BlendedMatrixHistory`; no bound check on the count `+0xF4C`) by `matrix_history_similar`; **on a match the kept list's weights (the first half-word of each of its pairs, as many as it holds) are copied over the caller's, its bones left** (checked 2026-10-12: a crosswise match thus swaps weights between bones), else the list is added. So near-identical blends share one palette entry. |
| `0x369540` | `matrix_history_similar` | read | Two blend lists alike: the same count (1–3) and first bone; one bone: the same weight; two: the same second bone and weight, or (by falling into the three-bone test) bones 2 and 3 as for three; three: the same bones 2 and 3 with |Δw₁| ≤ 10, |Δw₂| ≤ 20, |Δw₃| ≤ 20 (hundredths), or bones 2 and 3 swapped with their weights crosswise within those. |
| `0x3696F0` | `gfx_wait_idle` | read | vtable `+0x9C`: while vtable `+0x94` (`0x395AD0` → `0x382270`) says the renderer is busy, the thread object gp+0x2AF4's `+0x5C`, two thread-library calls (`0x3E5510(0)`, `0x3E4F80(0)`), its `+0x64`: yield until the render thread is idle. |
| `0x3697C0` | `gfx_draw_triangles_base` | read | Base `+0x244` (overridden by `0x379710`): for each triangle of byte indices, three 0x30-byte vertices (the positions + an offset, colours × 0.5 truncated, ST from an optional table, Q 1) through `gfx_draw_strip` (`+0x23C`) one triangle at a time; returns 2 with no triangles, else 0. |
| `0x369AB8` | — | read | Empty. |
| `0x369AC0`, `0x369AE8` | — | read | Wrappers of vtable `+0x3CC` and `+0x3C4` (from the modes' enter and leave). |
| `0x369B10` | `gfx_draw_cubic_base` | read | Base `+0x25C` (Ghidra has no function there; overridden by `0x381A50`): n vertices of a cubic, t = 0 … 1 in steps of 1/(n − 1), (t³, t², t, 1) × a 4 × 4 coefficient matrix (VU0), colour (int)(× 128) of the RGBA given, ST (0, 0), Q 1, handed to vtable `+0x24C`. |
| `0x369D88` | `gfx_apply_sway` | read | vtable `+0x2F4`: the plants' sway (above). |
| `0x369E78` | `bits_spread8` | read | A byte's bits spread to the even bits (0x0F0F, 0x3333, 0x5555 masks). Only from `0x369EA8`. |
| `0x369EA8` | `morton2` | read | spread(a) \| spread(b) << 1; **only the low 8 bits of each** (render.md says 16), no callers. |
| `0x393AF8`, `0x393B00`, `0x393B08`, `0x393B28`, `0x393B40`, `0x393B58`, `0x393B60` | — | read | Base vtable `+0x44` (empty), `+0x4C` (returns 0), `+0x64` (two ints stored as floats at `+0x00`, `+0x04`), `+0x6C`, `+0x74` (read back truncated), `+0x84` (empty), `+0x8C` (returns 1). |
| `0x393B68` | — | read | Base `+0x94` (returns 1), then inline accessors: `+0x270`, `+0x274`, the per-view-record tables `+0x0C`, `+0x2C`, `+0x4C`, `+0x6C`, `+0x8C` (words) and `+0xAC`… (floats) + 4·k. |
| `0x393DF0` | — | read | Base `+0x1D4`: writes (1, 1, 0, 1) to its result. |
| `0x393E10`, `0x393E18`, `0x393E20`, `0x393E28` | — | read | Base `+0x1E4`, `+0x1EC`, `+0x1F4` empty; `+0x204` returns `&+0xED8` (the state cache). |
| `0x393E30` | — | read | Base `+0x20C` (empty), then inline state helpers: reset to the default, set from a state, get, the Z-write bit, the layer. |
| `0x393F10` | — | read | Inline: 16 bytes to `+0xF04` + 16·k, and a copy of the same shape. |
| `0x394108`, `0x394110`, `0x394118`, `0x394120`, `0x394128`, `0x394130`, `0x394160`, `0x394168`, `0x394170`, `0x394178`, `0x394180`, `0x394188`, `0x394190`, `0x394198`, `0x3941A0`, `0x3941A8`, `0x3941B0`, `0x3941B8`, `0x3941C0`, `0x3941C8`, `0x3941D0` | — | read | Base vtable slots that do nothing (`+0x214`, `+0x21C`, `+0x254`, `+0x2C4`, `+0x2CC`, `+0x2D4`, `+0x324`, `+0x334`–`+0x364`, `+0x36C`–`+0x37C`, `+0x384`–`+0x39C`; `0x3941C8` (`+0x394`) returns 0). |
| `0x394138` | — | read | Base `+0x314` (empty); inline: the name cache's count `+0xE80` and its k-th record (`+0x280` + 12k). |
| `0x3941D8` | — | read | Base `+0x3A4` (empty); inline: the graphics global, `+0x10A8` (the terrain's default environment map) set/get, `+0x10B0`[k] set/get (the environment maps), `+0x10AC` set/get, `+0xF44` = 1. |
| `0x394238` | — | read | Base `+0x3BC` (empty); inline: ZTST, ATST and AREF set in the current state, a texture slot set, push, pop. |
| `0x394328` | `gfx_state_changed` | read | The current state against the cache `+0xED8` (four words, two textures): 1 when any differs. Then inline: the effect textures `+0xF50`[k] set/get, and the lights' falloff by distance (100 cm and under 1; else 100/d, 10⁴/d² or 10⁶/d³ by mode 1, 2, 3, others 1; and the same from an inverse distance × 100), the copies of what `lightset_add_world_light` uses (render.md). |
| `0x394688` | — | read | The light base class's destructor (vtable `0x4932A8`). |
| `0x3946B8` | — | read | Empty; inline: the Bézier manager gp+0x1170. |
| `0x394798`, `0x3947A0`, `0x3947A8`, `0x3947B0`, `0x394880`, `0x394888`, `0x394890`, `0x394898` | — | read | Empty light-class slots. |
| `0x3947B8` | — | read | `LightMan` `+0x0C`: the destructor through `0x38A978`. |
| `0x3947D8`, `0x3947E8`, `0x394838`, `0x394860`, `0x394868` | `lightinst_get`, `lightinst_pool_init`, `lightinst_pool_free`, `lightinst_clear`, `lightinst_next` | read | The light-instance pool (above). |
| `0x3948A0` | `draw_list_construct` | read | From `gfx_init`: the 2,600 records (0x80 bytes) and 1,024 state slots (0x18) zeroed with their textures −1, the last state the same; two empty loops left by the compiler. |
| `0x394C10` | `view_copy` | read | Copies a 0x22C-byte view (the view stack's push, `0x3760F8`, vtable `+0xAC`). |
| `0x394DB8` | `gfx_destruct` | read | `PS2GraphicsMan`'s destructor (vtable `+0x0C`): the base's. |
| `0x394E68`, `0x394E70`, `0x394E78` | — | read | vtable `+0x3C` `+0x59C4`, `+0x4C` `+0x5A4C`, `+0x2C` `+0x59C8` (the current view record's index). |
| `0x394E80`, `0x394EA0` | `gfx_view_width`, `gfx_view_height` | read | vtable `+0x54`, `+0x5C`: the current view record's (`+0x59CC` + 0xA4·`+0x59C8`) `+0x88`, `+0x8C`. |
| `0x394EC0` | — | read | vtable `+0xC4`: the viewport (`+0xBC`) from a rectangle of four floats. |
| `0x394F00` | — | read | vtable `+0x154`: `&+0x6B94`, the screen window. |
| `0x394F70` | — | read | vtable `+0x214`: the projected shadows' count `+0x13EC` set to 0; inline: the count, the k-th record (`+0x13F0` + 0xA0k), the state's kind, word 0 bits 10–11, a FIX byte. |
| `0x395020`, `0x395050` | `gfx_set_character_lightset`, — | read | vtable `+0x22C`: the ten qwords to `+0x6BB0` (render.md); `+0x234`: `&+0x6BB0`. |
| `0x395058` | — | read | vtable `+0x374`: empty. |
| `0x395060` | — | read | vtable `+0x394`: `+0x5A74` (the frames shown); then getters of `+0x5A84`, `+0x5A80`, `+0x5A3C`, `+0x5A40`, `+0x18F4` (the texture manager), `+0x5A88`, `+0x5A5C`, `+0x5A50`, setters of `+0x5AB8` (vertical blanks a frame), `+0x59E8` (1 or 0), and `+0x59FC` = a float held to 0–2. |
| `0x395230` | — | read | vtable `+0x314`: sets `+0x6D14`. |
| `0x395238`, `0x395280` | `gfx_camera_push`, `gfx_camera_pop` | read | vtable `+0xFC`, `+0x104` (above). |
| `0x3952A0` | `gfx_camera_set_angles` | read | vtable `+0x10C` (above). |
| `0x395788`, `0x3957B8`, `0x3957C0`, `0x395840`, `0x395878`, `0x3958B0` | `gfx_camera_set`, `gfx_camera_get`, `gfx_camera_mul`, `gfx_camera_identity`, `gfx_camera_translate`, `gfx_camera_rotate` | read | vtable `+0x114`–`+0x13C` (above). |
| `0x395A28` | `gfx_point_clip_flags` | read | The view opened if needed (`0x37D4A8`); a point through the view clip matrix `+0x58A0` with VU0 and `VCLIPw`: its clip flags. |
| `0x395AB0`, `0x395AD0` | — | read | vtable `+0x8C`, `+0x94`: the render thread's `0x382220` and `0x382270` (its state). |
| `0x395AF0` | — | read | vtable `+0x224` (empty); inline: a point's outcode against the rectangle `+0x6B70`–`+0x6B88`; the GS CSR's FIELD bit; a wait for the vertical blank (CSR VSINT cleared, polled) returning the field. |
| `0x395C38` | — | read | `0x382630` (the frame's swap and clear) with 1. |
| `0x395C58`, `0x395C60` | `gridmesh_valid`, `gridmesh_set_scale` | read | The grid mesh's vtable `+0x14` (`+0x1C8`: its arrays were allocated) and `+0x4C` (`+0x194` = f and `+0x198` = 32767 / f, the position scale; below, *The grid mesh*). |
| `0x395C78` | `texmgr_forget_bound` | read | From `renderer_build_lists`: the texture manager's bound cache (`+0x1F4C`–`+0x1F54`) set to −1. Then the toggle base's destructor (vtable `0x487FF0`). |
| `0x395CF8` | — | read | A toggle's destructor (probably `RenderToggles`') and accessors of gp+0x13E8–`0x14A0` (the render switches render.md names: gp+0x13FC hide the terrain, `+0x1400` the environment pass, `+0x1404` the shadow pass, `+0x1408` the sparkles, `+0x1418` models, `+0x1438` characters, `+0x1454` the sky, `+0x1458` the riders' environment map…). |
| `0x396018` | — | read | `Plants`' destructor and accessors of gp+0x136C–`0x1398` (the Plants Menu). |
| `0x396388` | — | read | A toggle's destructor and accessors of gp+0x10FC–`0x1110`. |
| `0x396418`, `0x396420`, `0x396438`, `0x396468`, `0x396470`, `0x396478` | — | read | Empty toggle slots; an array's k-th qword (`+0x08` + 16k); two toggle destructors. |
| `0x3964A8` | — | read | `DetailSystem`'s accessors: gp+0x1268–`0x128C` (the sparkles' Enable, Spin Scale, Count, sizes). |
| `0x396550` | — | read | A toggle's destructor and accessors of gp+0x13A0–`0x13E0`; its range runs on into `gfx_set_character_lights` (`0x396690`, render.md). |
| `0x396880` | — | read | `ScreenTint`'s destructor and accessors of gp+0x1500–`0x15BC`; inline: the tint's three factors packed as 0xFF000000 \| (int)(255 v₀) << 16 \| (int)(255 v₁) << 8 \| (int)(255 v₂) (`gp+0x150C`–`0x1514`), the lightning's colour × strength per channel (gp+0x15C4 × `0x15C8`/`0x15CC`/`0x15D0`), and one value stored to `+0x1518`, `+0x151C`, `+0x1520`. |
| `0x396C48`, `0x396C68` | — | read | The render unit's static constructor and destructor: `render_static_init(1 or 0, 0xFFFF)`. |

## The full-screen passes' helpers, emitters, DMA and the toggles' objects (`0x36A528`–`0x375E38`)

**Fog and glow.** `fog_upload_clut` (`0x36A528`) is the fog's CLUT upload render.md names: BITBLTBUF to the given block (buffer width 1, PSMCT32), TRXREG 16 × 16, an IMAGE of 0x40 qwords by DMA `ref`, TEXFLUSH. `fog_apply_flat` (`0x36B128`, no callers) is an unused other way to apply the fog: per view, flat sprites of the fog colour (× 256) in 32-pixel strips at Z 0x7FFF under ZTST GREATER, ALPHA_1 0x11 ((Cd − Cs)·Ad + Cs: the fog by the frame's alpha), then FRAME, XYOFFSET and SCISSOR put back. The glow's resample (`0x36B518`) and add-back (`0x36BED8`) were checked against render.md's account (*Light glow*): it holds, and these rows now count as read. `glow_copy_settings` (`0x36C280`) copies the seven globals gp+0x12FC–`0x130C`, `0x1318`, `0x131C` into the view's `+0x6CD4` + 0x1C·view.

**Emitters' classes.** The base particle emitter (vtable `0x492AD0` at `+0x18C`; render.md's `emitter_*` functions work on its block at `+0x10`) and the dynamic emitter (vtable `0x492A88` at `+0x1F8`: `+0x178` the particle count, −1 when none, `+0x1A0` positions and `+0x1A4` velocities, a qword each, `DynEmitterData Positions`/`Velocities`; `+0x170`, `+0x174`, `+0x17C`, `+0x1E0`, `+0x1E4`–`+0x1F6`) and `mEmitter` (vtable `0x492A40`, 0x210 bytes, adds `+0x204` a colour word a particle, `DynEmitterData Colours`, and `+0x200`). Each saves and restores a few fields through a stream's vtable (`+0x0C` write, `+0x14` read). A reset clears the positions and velocities to the zero vector (`0x4FEB20`) and `mEmitter`'s colours to (0, 0, 0, 0) (gp+0x2928, set to zero once behind the flag gp+0x292C).

**DMA kickers** (Sony-style register code of the game's own, `0x371480`–`0x3719E0`): send a block to the GIF in normal mode (after a VIF1 FIFO write of `MSKPATH3 0`, `0x44B030`, and GIF MODE IMT), to the GIF, VIF0 or VIF1 in normal mode, to the scratchpad and back (`scratch_load` `0x371850`, `scratch_store` `0x371918`, through `0x38F258`/`0x38F288`), to VIF1 or the GIF in chain mode (`0x3719E0`, `0x371AD8`; tag transfer with flag 1), each optionally waiting before (flag 4) and after (flag 2) for the channel. Addresses at or above 0x70000000 are the scratchpad (its offset with bit 31). render.md had `0x371480` as a GS-to-memory read and `0x371AD8`–`0x371E88` as classes with vtables `0x492020`–`0x492060`: those words are the jump tables of `dma_chain_flatten` (`0x371CD8`, `0x371E88`, no callers), which copy a DMA chain into one packet (`cnt` data copied, `ret` ends it, a `ref` to one of three given addresses replaced by a `NOP` qword or by `STROW`/`STMOD`), and a third copy in `0x371AD8`'s range.

**The tube and the path arrow.** `tube_construct` (`0x372060`, from `flexrail_new` and `flexrail_load` with 8n − 9 points, script-objects-1.md): vtable `0x4929D8`, `+0x04` the count, `+0x08` the points; the first one built fills a static strip of 262 vertices at `0x500E40` (0x30 bytes: ST (0, k & 1), Q 1, the colour gp+0x1108–`0x1110` (96, 96, 96) with alpha 255). Its tick (`0x372040` → `tube_update_colour` `0x3720F0`) rewrites the colour when the three ints changed (cached as floats at gp+0x1158–`0x1160`). Its draw (`tube_draw`, `0x372208`, vtable `+0x1C`; while the Tube toggle's "Enable" gp+0x10FC, 1 on the disc): s the unit side across the line from the first to the last point (its cross with Z), then per point P two strips' vertices P + (−s × 2.5 − Z × 5) and P, and P and P + (s × 2.5 − Z × 5) (gp+0x1100, `0x1104`), drawn as one strip of (n + 1)·4 vertices (`gfx_draw_strip`, flag 2) under the default state, then the line of the points (vtable `+0x24C`): a grey V-shaped trough 5 cm deep under the rail's line. No caller of vtable `+0x1C` was found, and `flexrail_draw` draws nothing (script-objects-1.md), so whether a tube is ever drawn is open. The path arrow (`0x3725E0`, vtable `0x4929A8`, from `vfx_man_construct`) fills 8 vertices at `0x503F60` with its colour (gp+0x1130–`0x113C`: (0, 0, 255, 255)); its "Enable" is off.

**The Bézier vertex caches** (`bezier_caches_init`, `0x3726B8`, from `bezier_man_init` with 900, 220, 140 records and the normal caches' counts). Per level (4 × 4, 6 × 6, 8 × 8): 12-byte records (`4x4CacheRecord`…: the patch, flags, the normal block or −1) with a free stack each, and blocks of positions (12 bytes a vertex: 0xC0, 0x1B0, 0x300), and two of texture coordinates (8 bytes a vertex) a level; the power-basis tables (t³, t², t, 1) at t = k/3, k/5, k/7 (`gp−0x2818`–`−0x2810`: 0.33333334, 0.2, 0.14285715) and the derivative tables (3t², 2t, 1, 0) at the same t (`gp−0x280C`–`−0x2804`); the normal caches likewise when asked. `bezier_caches_reset` (`0x373510`, from the manager's `0x38ACA8`) empties them. The flush marks the records its lists use this frame (`bezier_cache_mark` `0x3745C8` for the three uniform lists, `0x374620` for the mixed one: flags |= 0xC | 1 << the view) and then ages them (`bezier_cache_age` `0x374678`): a record unmarked loses flag 4, then flag 8 the next frame, and the frame after that is freed (its patch's slot `+0x1A6` + 2·level set to −1, its normal block and slot back on the free stacks): **a patch's cache lives two frames past its last use**.

**A patch's grid** (`0x3742E0`, read, calls these per level): `bezier_cache_positions` (`0x373CC0`): with the patch's 16 coefficient qwords as four groups of four (`+0x40`–`+0x130`), for each row j (outer) A_r = ((G_r0 b_j.x + G_r1 b_j.y) + G_r2 b_j.z) + G_r3 b_j.w, then for each i (inner) P = ((A_0 b_i.x + A_1 b_i.y) + A_2 b_i.z) + A_3 b_i.w (VU0 `MULA`/`MADDA`, so the products are summed in the accumulator in that order), stored as three floats. `bezier_cache_texcoords` (`0x373DD8`): the texture's corners c₀ … c₃ (`+0x20`–`+0x38`), s = 1/(n − 1) (a division, not the table's constant); each row starts at L and ends at R (c₀ and c₁ at first, then L += (c₂ − c₀)·s and R += (c₃ − c₁)·s a row) and steps p += (R − L)·s along it: **accumulated sums, not k·s products**. `bezier_cache_lightmap` (`0x373F80`): from (u, v) `+0x10` by the extent `+0x18`, the inner index stepping v by dv·s and the outer stepping u by du·s, accumulated the same way: **the lightmap's u runs along the rows' index and v along the inner one**, the other way round from the texture's.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x36A528` | `fog_upload_clut` | read | The fog CLUT's upload (above). |
| `0x36B128` | `fog_apply_flat` | read | An unused fog pass by the frame's alpha (above); no callers. |
| `0x36B518`, `0x36BED8` | `glow_resample`, `glow_add_back` | read | render.md's account checked in the decompile (above). |
| `0x36C280` | `glow_copy_settings` | read | The seven glow globals into the view's settings. |
| `0x36C9C0`, `0x36CAE8` | — | read | No references: `+0xB0` = 2a − b, `+0xC0` = b − a, `+0xD0` = 0; and `+0xE0` = v × `+0x0C` / (f × `+0x4C`) (VU0 `DIV`), returning `+0x4C`. Dead emitter setters. |
| `0x36FB58`, `0x370298` | `emitter_construct`, `emitter_destruct` | read | The base emitter: vtable at `+0x18C`, its block (`0x2F7790` on `+0x10`), `+0x0C` and `+0x184` 0; the destructor frees on bit 0. |
| `0x3705E8`, `0x370638` | `emitter_save`, `emitter_load` | read | 12 bytes (`+0x00`, `+0x18`, `+0x0C`) through the stream; the load re-runs `emitter_bounds` (`+0x10`, `+0x160`). |
| `0x3706A0`, `0x370748` | `dynemitter_construct`, `dynemitter_destruct` | read | The dynamic emitter (above); the destructor frees the arrays. |
| `0x3707A0`, `0x370838`, `0x3708A0` | `dynemitter_alloc`, `dynemitter_free`, `dynemitter_reset` | read | The positions and velocities (count × 16 bytes each); freed (with flag 1 the count −1 and `+0x170` 0); zeroed with `+0x17C`, `+0x1E0`. |
| `0x370DF8`, `0x370E58` | `dynemitter_save`, `dynemitter_load` | read | 20 bytes (`+0x00`, `+0x28`, `+0x174`, `+0x170`, `+0x17C`). |
| `0x370FF8`, `0x371038`, `0x371088`, `0x3710F0`, `0x371140` | `memitter_construct`, `memitter_destruct`, `memitter_alloc`, `memitter_free`, `memitter_reset` | read | `mEmitter` (above): the colours array added to the dynamic emitter's. |
| `0x371480` | `dma_send_gif_path3` | read | The GIF send after unmasking PATH3 (above), then the run of normal-mode kickers. From `0x2EC1A0` (the lens effects) and the frame swap `0x382630`. |
| `0x371850`, `0x371918` | `scratch_load_dma`, `scratch_store_dma` | read | Memory to scratchpad (`SPR_TO`) and back (`SPR_FROM`), with the wait flags; `0x371918`'s range also holds `dma_vif1_send_chain` (`0x3719E0`). |
| `0x371AD8` | `dma_send_gif_chain` | read | GIF chain mode (CHCR 0x104, 0x144 with tag transfer), MODE IMT; its range: GIF stall and address registers, the DMAC's `D_CTRL`, and a chain copier. From `0x383358`. |
| `0x371CD8`, `0x371E88` | `dma_chain_flatten`, `dma_chain_flatten_2` | read | Two copies (above); no callers. |
| `0x372040` | `tube_tick` | read | vtable `+0x14` (and in a second vtable): `tube_update_colour`. |
| `0x372060` | `tube_construct` | read | (above). |
| `0x3720F0` | `tube_update_colour` | read | (above). |
| `0x3721A0` | `tube_destruct` | read | Frees the points; the toggle base's vtable `0x487FF0`; frees on bit 0. |
| `0x372208` | `tube_draw` | read | (above). |
| `0x3725E0` | `patharrow_construct` | read | (above); then an inline comparison (a − b of two words). |
| `0x372670` | `bezier_caches_construct` | read | Zeroes `+0x0C`–`+0x14` (the rest of its body is dead loads). |
| `0x3726B8` | `bezier_caches_init` | read | (above). |
| `0x373310` | `bezier_caches_free` | read | Frees every array; no callers. |
| `0x373510` | `bezier_caches_reset` | read | (above); its range ends with two inline matrix-times-vector copies (FPU). |
| `0x373CC0`, `0x373DD8`, `0x373F80` | `bezier_cache_positions`, `bezier_cache_texcoords`, `bezier_cache_lightmap` | read | A patch's grid (above). |
| `0x3745C8`, `0x374620`, `0x374678` | `bezier_cache_mark`, `bezier_cache_mark_mixed`, `bezier_cache_age` | read | The caches' upkeep (above). |
| `0x3747D0`, `0x3747E8` | `bezier_base_construct`, `bezier_base_destruct` | read | vtable `0x493190` at `+0x04`, gp+0x1170 = this (cleared by the destructor, which frees on bit 0). |
| `0x375438`, `0x375458` | `shadow_construct`, `shadow_destruct` | read | A rider's shadow: texture `+0x170` −1, size `+0x174`, `+0x178` 128 × 128; the destructor unlocks the texture and frees it (vtable `+0x194`). |
| `0x375528`, `0x375540` | — | read | A toggle's constructor (vtable `0x492970`) and an empty slot. |
| `0x375DA8` | `gfx_shutdown` | read | vtable `+0x1C`: the vertical-blank handler (cause 2, `+0x5AC0`) and the VIF1 DMA handler removed, the render thread terminated and deleted (`+0x5AD0`), its two semaphores deleted (`+0x5AC8`, `+0x5ACC`), the draw list freed, `texmgr_shutdown`, the texture manager freed, the interrupt object `0x5053D8`'s handlers removed. |

## Views, video modes, text and the texture methods (`0x3762A8`–`0x37DA80`)

**The view stack.** `gfx_view_pop` (`0x3762A8`, vtable `+0xB4`; render.md's push is `+0xAC`) takes the 0x230-byte entry at `+0x6D20` + 0x230·depth and puts back the viewport (`+0x5900`), the scissor (its saved index, or found again by `draw_list_find_scissor` when −1), `+0x5908`, `+0x590C`, `+0x5910`, the projection (`+0x6AF0`), the screen rectangle (`+0x6B70`–`+0x6B8C`), every matrix from `+0x5780` to `+0x58FC` and the depth-key scale (`+0x5920`–`+0x592C`), and clears `+0x6B90`. `gfx_viewport_clamp` (`0x376478`, from `render_set_viewport`, `render_set_projection` and `0x376F98`): x, y, w, h floats to the u16 viewport, a negative x or y moving into the size, x and y held below the screen's size (vtable `+0x54`, `+0x5C`), w and h to what's left, at least 0. The top entry's `+0x18` (vtable `+0xEC`) and `+0x18`, `+0x10`, `+0x14` (`+0xF4`) are the floats render.md mentions.

**The screen window** (vtable `+0x144`, `0x377490`): mode 0 (0, 1, 1, 1), 1 (0.125, 1, 1, 0.75), 2 (0, 1, 0.75, 1) into `+0x6B98`–`+0x6BA4` (other modes keep the floats); `+0x14C` (`0x377520`) sets all five. Mode 1 is a band 0.75 of the height starting an eighth down: the letterbox; who sets it is not traced here.

**Video modes.** `gsmem_mode_blocks` (`0x37B780`): the GS memory a frame and Z buffer need, in 256-byte blocks: (frame pages + Z pages) × 32, a page 64 × 32 pixels for 32- and 24-bit formats (PSM 0, 1, 0x30, 0x31) and 64 × 64 for 16-bit ones (2, 0xA, 0x32, 0x3A); the display's format goes through a jump table (`0x492360`). `gs_psm_compatible` (`0x37B878`): whether a frame and Z format may pair (a jump table at `0x492450`). **The dither matrix** (`gs_set_dimx`, `0x37BCD8`, from `gfx_init` with the table `0x492208`): DIMX at `+0x59E0` = rows (0, −4, 1, −3), (−2, 2, −1, 3), (1, −3, 0, −4), (−1, 3, −2, 2) (the words 0 4 1 5 / 6 2 7 3 / 1 5 0 4 / 7 3 6 2 as 3-bit signed), and `gfx_init` sets DTHE (`+0x59D0`) to 1; the GS dithers only into 16-bit frames, and this one is 32-bit. `gfx_set_clear_colour` (`0x37C0B0`, from `gfx_init` with (1, 1, 1)): an RGB held to 0–1, × 128, to `+0x59EC`–`+0x59F4`; `gfx_set_clear_alpha` (`0x37C260`, from `gfx_init` with 0): (1 − a) × 128 to `+0x59F8`. The frame's clear (`0x382630`) blends its sprite when `+0x59F8` isn't 128 and scales the colour by `+0x59FC` (1.0; a setter holds it to 0–2).

**Text in 3D** (`gfx_draw_glyphs16`, `0x378B68`, vtable `+0x28C`, from `0x391980`): `gfx_draw_glyphs`' twin (ui.md, *Fonts*) for strings of 16-bit codes, with a second way to place them: when the top view entry's `+0x20` is 0, each glyph's centre goes through the view-projection `+0x6B30`, is divided by w, and the glyph's half-size is scaled by the projection's `+0x6AF0`/`+0x6B04` over w (so text in the world shrinks with distance); otherwise as in 2D (x × `+0x6AF0` + `+0x6B20`, y × `+0x6B04` + `+0x6B24`, z from `+0x6B18`, `+0x6B28`). A glyph's record (12 bytes: the code, width and height bytes, the atlas position, advance, x and y offsets) is found as `gfx_draw_glyphs` does; the colour R, G, B × 204 and A × 128; PRIM 0x56; one draw record.

**Triangles** (`gfx_draw_triangles`, `0x379710`, vtable `+0x244`, from the UI's `0x3A3548`): kind 3 and no VU constants set in the state; a matrix (the identity moved by the given offset) times the view-projection `+0x6B30`, each vertex through it and divided by w (VU0 `DIV`), packed as XYZ2 with no further scaling; without a texture (`+0x10` < 0): n × 3 indexed vertices (RGBAQ (R, G, B, A × 0.5), XYZ2; PRIM 0x4B, a Gouraud triangle with blending); with one: PRIM 0x5B with ST from a table and the colour × 0.5, **but only n vertices are written while the GIF tag announces n triangles of three** (the loop runs to the triangle count). Either nothing draws textured triangles through it or that path shows garbage; not checked.

**The world's textures** (`tex_register_shape`, `0x37C400`, vtable `+0x174`; render.md has the world's textures coming through here): the shape block's type byte picks the texture type (1: 11, or 12 with flag 0x2000; 2: 9, or 10; 3: 2; 5: 0; others 0), the pixels at `+0x10` (or at the offset `+0x10` holds with flag 0x1000), the size at `+4`/`+6`, the levels from `+0x0C`'s top four bits, then vtable `+0x17C` (`tex_register_marked`, `0x37C638`: `tex_register` and the slot marked in `+0x3838`). **Then, for a texture with levels whose i16 at `+0x08` (s) is not 0, the mipmap's K is set from it** (`0x37CBD0` → `tex_set_filter`, MMIN 5, MMAG 1, L 0): K = (int)(−16 × log₂(240 / (s × 6.1035156e-05))) (in doubles: `log` × 1/ln 2 at `0x492720`, × 16, truncated), held to −0x7FF … −0x87. That replaces `tex_register`'s −0xB9 (render.md, *Textures*): level 0 lasts to a depth of 240 × 16384 / s cm. **On the disc** (`world-dump` of kind 9, 702 textures, 601 with levels): 54 have s = 0 and keep −0xB9 (30.2 m); the others range from s = 32767 (K −135, level 0 only to 3.5 m; 14 textures) to s = 136 (K −237, 288 m), e.g. 493 → 78 m, 1143 → 33 m, 1727 → 22 m. ssh.md calls the field "centre x".

**The load sets.** Textures registered during a load (`tex_load_begin`, vtable `+0x164`, `0x37C300`: the marks `+0x3838` cleared, the texture manager's `+0x1F58` set to the argument) are marked; `tex_load_commit` (`+0x3CC`, `0x37C348`) copies the marks to `+0x18F8`; `tex_load_free` (`+0x3C4`, `0x37C370`) frees every texture marked there (vtable `+0x194`). The modes' enter and leave call the last two (render.md). `tex_free_marked` (`+0x194`, `0x37C690`) frees one and clears its mark; `tex_valid` (`+0x19C`, `0x37C6D0`): −1 counts as valid, else whether the slot has a record.

**Render targets as draw records** (render.md's `+0x1AC`, `+0x1B4`, `+0x1BC`): `gfx_target_begin` (`0x37CE88`) emits `tex_target_begin`'s registers as a draw record; `gfx_target_end` (`0x37CF90`, not a Ghidra function) puts FRAME (`+0x5A84` \| `+0x5A50` << 16 \| `+0x5A3C` << 24), the scissor of the viewport and XYOFFSET (`+0x5A30`, `+0x5A34`) back, as a record; `gfx_target_clear` (`0x37D340`) emits `tex_target_clear` as a record with `+0x1E` = 1 (linked after the one before, unsorted, as the terrain's environment pass is). **The transition's capture** (`gfx_capture_screen`, `0x37C7D8`, vtable `+0x1EC`; `+0x1DC`/`+0x1E4` make and free its target): one sprite of the whole frame (as a 1024 × 1024 CT32 texture, nearest, TEXA (0x80, 0x80), colour 0x80, no blending) into the target's 256 × 256, then TEXFLUSH, the scissor put back and `+0xF44` = 1: the screen shrunk for a transition.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3762A8` | `gfx_view_pop` | read | vtable `+0xB4` (above). |
| `0x376478` | `gfx_viewport_clamp` | read | (above). |
| `0x3766D0`, `0x376750`, `0x376768` | — | read | vtable `+0xE4` (render.md: the viewport as floats), `+0xEC`, `+0xF4` (above). |
| `0x377490`, `0x377520` | `gfx_set_window_mode`, `gfx_set_window` | read | vtable `+0x144`, `+0x14C` (above). |
| `0x378B68` | `gfx_draw_glyphs16` | read | (above). |
| `0x379710` | `gfx_draw_triangles` | read | (above). |
| `0x379F70` | `gfx_strip_end` | read | From `0x2E7738` (the effects' strips): the packet stack popped (`0x38F1B8`), a draw record from `+0x5A28` to the end, the kind and VU constants cleared in the state, `+0x5A28`, `+0x5A2C` 0. |
| `0x37A080` | `gridmesh_new` | read | vtable `+0x264`: a `cPS2GridMesh` (0x1CC bytes) built (`0x384C88`); with flag 0x40000000, deleted (its `+0x0C`, 3) and 0 returned when its `+0x14` method fails. |
| `0x37B590` | `gfx_set_kind7_matrix` | read | vtable `+0x32C`: a 7-qword DMA `ret` packet (a GIF tag and the given 4 × 4 matrix, VU0) in the packet buffer; the state's kind 7 and its VU-constant word the packet's address. |
| `0x37B780`, `0x37B878` | `gsmem_mode_blocks`, `gs_psm_compatible` | read | (above). |
| `0x37BCD8` | `gs_set_dimx` | read | (above). |
| `0x37C0B0`, `0x37C260` | `gfx_set_clear_colour`, `gfx_set_clear_alpha` | read | (above). |
| `0x37C300`, `0x37C348`, `0x37C370` | `tex_load_begin`, `tex_load_commit`, `tex_load_free` | read | (above). |
| `0x37C3E0` | — | read | vtable `+0x16C`: the texture manager's `+0x1F58` set. |
| `0x37C400` | `tex_register_shape` | read | (above). |
| `0x37C638` | `tex_register_marked` | read | vtable `+0x17C` (above). |
| `0x37C690`, `0x37C6D0` | `tex_free_marked`, `tex_valid` | read | (above). |
| `0x37C728`, `0x37C770` | `gfx_target_new`, `gfx_target_free` | read | vtable `+0x1DC`: a render target (`+0x1A4`) kept at the caller's `+0x04`; `+0x1E4`: unlocked and freed, −1. |
| `0x37C7D8` | `gfx_capture_screen` | read | (above). |
| `0x37CBD0` | `gfx_tex_set_filter` | read | `tex_set_filter` on the texture manager. |
| `0x37CBF0` | `tex_update_shape` | read | vtable `+0x184`: new data for a texture from a shape block, the same type mapping; a RefPack block (0x10FB) unpacked first into a temporary (`unpack`, `0x3B4348`); then `tex_update_data` (`+0x18C`). |
| `0x37CE58` | — | read | vtable `+0x18C`: `tex_update_data`. |
| `0x37CE88`, `0x37CF90`, `0x37D340` | `gfx_target_begin`, `gfx_target_end`, `gfx_target_clear` | read | (above). |
| `0x37D278` | — | read | vtable `+0x1A4`: `tex_register_target`. |
| `0x37D448`, `0x37D478` | `tex_width`, `tex_height` | read | 1 << TEX0's TW, TH. |
| `0x37DA20`, `0x37DA80` | — | read | render.md's account holds (a point through `+0x58A0`, divided and scaled, or not). |

## Lines, curves and the grid mesh (`0x37FEC0`–`0x385C78`)

**Lines** (`gfx_draw_line_strip`, `0x381610`, vtable `+0x24C`; render.md had it as a grid mesh's draw, corrected): n vertices of 0x30 bytes (colour, ST, position) projected through the view-projection `+0x6B30` and divided by w; each gets an outcode against the screen box `+0x6B70`–`+0x6B88` (x below/above 2/1, y 8/4, depth 0x20/0x10; a negative 1/w flips all six, xor 0x2F); a segment with both ends inside is added to the current strip, one with both outside the same side is dropped, any other is clipped (`line_clip`, `0x383560`) and a new strip started where it re-enters. The strips go out as line strips (`linestrip_close` `0x384910`: a GIF tag with PRIM 0x4A, a Gouraud line strip with blending, then RGBAQ, ST, XYZ2 a vertex; `linestrip_begin` `0x3848E8`, `linestrip_new` `0x384BF8`, `linestrip_end` `0x3849A0`, one draw record). Its users (render.md: 11) are the debug views and the avalanche's drawing.

**Curves.** `gfx_draw_cubic` (`0x381A50`, vtable `+0x25C`): kind 3, a packet of `UNPACK` (8 qwords to VU 0x88): a GIF tag of n vertices in the colour (× 128), the 4 × 4 coefficient matrix and n, then `MSCAL 1918` of the kind-3 program, which evaluates and kicks the curve as a line strip (the base's `0x369B10` does it on the EE). `gfx_draw_circle` (`0x381CB0`, vtable `+0x2BC`, no callers): a 16-point ring (a unit table at `0x4FF5C0` built once from 0.38, 0.71, 0.92) of a radius about a point in view space, every point to a depth of 750 cm (`gp−0x275C`), every second to 2000, every fourth beyond (unless a step is given), nothing past 3000 cm (`gp−0x2760`), drawn under the identity camera.

**The grid mesh** (`cPS2GridMesh`, 0x1CC bytes, vtable `0x492B78`, `gridmesh_new`; the flags' dynamic mesh, script-objects-1.md): `gridmesh_construct` (`0x384C88`): `+0x190` the columns, `+0x192` the rows, `+0x1BC` rows − 1 strips of 2 × columns vertices, `+0x194` = 20000 and `+0x198` = 1.63835 (`gp−0x2740`, `−0x273C`: positions are stored as i16 of cm × 1.63835, about ±200 m in 0.6 mm steps, and drawn × 20000 / 32768), the batches laid out by `gridmesh_layout` (`0x385A00`, as many strips a batch as VU memory holds) and two copies of the chain built (`gridmesh_build_chain` `0x385C78`: per batch the strip lengths, `UNPACK V2-16` UVs, `V3-16` positions, `V4-5` colours, `MSCAL 1124` for the first batch and `1131` for the others). Its setters write the back copy (both the first time): positions (`0x385588`: × 1.63835, truncated to i16), colours (`0x3855F0`: (A, R, G, B) floats × 32, each held to 0–31, the alpha bit set when A × 32 truncates to non-zero; RGBA 5551, which the `UNPACK` expands × 8, so 1.0 becomes 248, 1.94 under MODULATE), UVs (`0x3856F0`: × 4096 as i16), each strip vertex (i, j) then (i, j + 1) for i along the row; a write marks it dirty and the next draw flips the copies. `gridmesh_draw` (`0x385760`, vtable `+0x44`): kind 3, the given texture, the matrix scaled by 20000 (w kept), `model_vu_header` with draw flags 0x20 (clipped) or 0x22 with a UV matrix (routine 381: the flags' scroll), a DMA `call` of the front copy, one draw record.

`instance_read_quad` (`0x37FEC0`, vtable `+0x30C`, not a Ghidra function; script objects and the crowd): the first four vertices of an instance's first mesh as floats: positions (i16 × the model's scale × 1/32768, `gp−0x2768`), UVs (× 1/4096) and the tail's RGBA 5551 colours (each 5-bit channel × 1/31, `gp−0x2764`; the alpha bit 0 or 1).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x37FEC0` | `instance_read_quad` | read | (above). |
| `0x381610` | `gfx_draw_line_strip` | read | vtable `+0x24C` (above). |
| `0x381A50` | `gfx_draw_cubic` | read | vtable `+0x25C` (above). |
| `0x381CB0` | `gfx_draw_circle` | read | vtable `+0x2BC` (above); no callers. |
| `0x382280` | `render_thread_entry` | read | The thread's entry: `render_thread_loop`. |
| `0x3832C0` | `gfx_upload_to_frame` | read | No callers: waits for the GS path (`0x423C20`), then `gs_upload_image` into the frame buffer (`+0x5A84` × 32, its format `+0x5A3C`). |
| `0x383358` | `gs_upload_image` | read | An image to GS memory at once: BITBLTBUF/TRXPOS/TRXREG/TRXDIR and IMAGE tags built in the scratchpad, split into pieces under 0x7FFF0 bytes (bytes a row by format: 4 for PSMCT32, 3 for 24, 2 for 16, 1 for PSMT8, ½ for PSMT4), then `dma_send_gif_chain` with the waits. |
| `0x383560` | `line_clip` | read | From `gfx_draw_line_strip` only: Cohen–Sutherland on the segment's two outcodes, plane by plane in the order far (0x20, the box's `+0x78`/`+0x7C`), near (0x10, `+0x88`/`+0x8C`), top (8), bottom (4), left (2), right (1): the outside end moved to the plane at t from the other, its screen x, y, depth and 1/w interpolated, its ST by t × w/w_plane at the depth planes and by t at the others, its four colour words as integers; after each depth or y cut the moved end's x/y outcode is recomputed and the segment dropped (0) when both codes share a bit; 1 when something remains. |
| `0x3848E8`, `0x384910`, `0x3849A0`, `0x384BF8` | `linestrip_begin`, `linestrip_close`, `linestrip_end`, `linestrip_new` | read | The line strips' writer (above); `linestrip_end` adds the draw record and frees the writer with flag 1. |
| `0x384C88` | `gridmesh_construct` | read | (above). |
| `0x384DB0`, `0x384DE0` | `gridmesh_base_destruct`, `gridmesh_destruct` | read | The base (vtable `0x4932A8`) and the mesh's destructor (frees `+0x19C`). |
| `0x384E38`, `0x384F60`, `0x385080`, `0x385208` | `gridmesh_set_positions`, `gridmesh_set_uvs`, `gridmesh_set_positions_colours`, `gridmesh_set_all` | read | vtable `+0x1C`, `+0x24`, `+0x2C`, `+0x34` (above). |
| `0x385588`, `0x3855F0`, `0x3856F0` | `gridmesh_put_position`, `gridmesh_put_colour`, `gridmesh_put_uv` | read | (above). |
| `0x385730` | — | read | vtable `+0x3C`: the draw with the texture of the caller's record. |
| `0x385760` | `gridmesh_draw` | read | (above). |
| `0x385A00`, `0x385C78` | `gridmesh_layout`, `gridmesh_build_chain` | read | (above). |

## Models' load, the Bézier manager's rest, 2D, the scratchpad ring, swizzles, VU0 and text (`0x386138`–`0x392B98`)

**A rider model's fix-up** (`charmodel_fixup`, `0x386240`, vtable `+0x36C`; rider.md and render.md give its material rules, checked here): the offsets made pointers (the part lists, the batches' chunk lists, each chunk's start and end); per part (0x14 bytes) its material record (0x20 bytes: a 16-character name, then a second name and a float): the part's byte `+0x0A` = that float × 128 when the second name isn't empty, else 0 (the FIX of `alph` parts, render.md); flag 0x8000 for names starting `alph` (`0x4A3D30`, `strncmp` 4) or `ea`; the environment map index from a second name `env0`–`env9`; the texture through `texmgr_find`. Each skinned batch's (0x50 bytes) and each blend list's bone indices are moved by their skeleton's base (a table the caller passes, 4 bytes a skeleton). **Each blend list (count 1–3 of (weight in hundredths, bone)) then goes through `matrix_history_merge`**: when an earlier list is near it (`matrix_history_similar`: the same bones, weights within 10, 20, 20 hundredths) its weights are copied over this one's; then the model's own palette list (its sixth argument, with the count its fifth points at) is searched for an exact match (tolerances 0) and the list's palette slot set to it or a new slot added; finally each batch's bone references become those slots. The history (`gfx+0xF48`, 512 entries) lives from one `matrix_history_free` (the model load `0x30D8F8`) to the next, so which weights a rider's vertices end with can depend on the models loaded before it. **The palette** (`gfx_blend_bone_palette`, `0x386720`): per slot M = B₀ · (w₀ · I) then M = M · 1 + Bₖ · (wₖ · I) for the others (VU0 `MULA` by vf0.w, `MADD`), the weight an integer turned to float (`ITOF0`) and I = 0.0099999998 (`0x3C23D70A`, loaded with `CTC2`); no normalisation.

**The Bézier manager's rest**: `bezier_man_destruct` (`0x38AA00`: vtable `0x4930D0`, `bezier_man_free_caches` `0x38AC48`, which frees the normal caches `+0x440`–`+0x448`, then the base's destructor); `0x38ACA8` (`bezier_caches_reset` on `+0x10`); `0x38D188` (its own vtable `+0x8C`, the lists emptied); `0x38D1B0` (empty; inline: a float through VU0). `bezier_draw_wireframe` (`0x38C0E0`, no callers): a patch's n × n grid drawn as line strips, rows then columns (colour 0x80, `gfx_draw_line_strip`). **`sparkles_draw_all`** (`0x38D4B8`) checked against render.md's prose (*Sparkles*: the state, the all-8 list and the mixed records of level 2, each patch's 432 bytes loaded into the scratchpad first): it holds; render.md's table row ("the flush's end") is wrong. `irradiance_find` (`0x38A7A0`; render.md) compares the name with each record's 8-byte name (`strcmp`) and gives its index, or 0 when none matches; `irradiance_get_by_name` (`0x38A770`) is `irradiance_get` of it; `irradiance_free` (`0x38A900`); `lightman_base_construct` (`0x38A960`: vtable `0x493048`, gp+0x2B1C).

**2D** (the UI framework's quads; ui.md). `xform2d_point` (`0x38DBF8`, 16 callers): (x, y) by a 2D affine matrix (floats `+0x00`, `+0x04`, `+0x0C`, `+0x10`, `+0x18`, `+0x1C`: x' = m₀x + m₃y + m₆, y' = m₁x + m₄y + m₇), z 0, w 1. The quads fill four 0x30-byte vertices (render.md, *2D and text*) and hand them to `gfx_draw_strip` as a 4-vertex strip in the order (x, y + h), (x, y), (x + w, y + h), (x + w, y): a plain rectangle (`0x38DD50`), with UVs (`0x38E138`, `0x38E288`), through the matrix (`0x38DE38`, `0x38DFB8`, `0x38E3D0`, `0x38E5B0`), and two that take a colour in 0–255 and scale it to the GS's 0–128 (`0x38E790` from the debug module, `0x38E8E0` with no callers).

**The scratchpad ring** (render.md's "packet stack", gp+0x139C; `scratchring_config` `0x38EE50`): the 16 KB scratchpad split into 1 to 3 buffers by mode (1: one of 0x400 qwords; 2–5: two of 0x200, 0x1C0, 0x180, 0x140; 6: three of 0x100), the rest after them the free scratch gp+0x2B14 (0 when none is left). `scratchring_acquire` (`0x38EFB0`) takes the next buffer for a destination in main memory and a size; `scratchring_acquire_load` (`0x38F048`) also fills it from memory; `scratchring_release` (`0x38F0E8`) sends its first n bytes to the destination (SPR_FROM DMA, non-blocking) and moves on, returning the destination's end; `0x38F0B0` releases a whole buffer, `scratchring_release_to` (`0x38F1B8`) up to a pointer (rounded up to 16 bytes), `0x38F1F8` skips one (and inline maps a scratch pointer to its destination). `spr_wait_from`, `spr_wait_to` (`0x38F2B8`, `0x38F300`) poll the SPR channels; `scratch_load` (`0x38F258`) and `scratch_store` (`0x38F288`) move a block between memory and the free scratch. Packets are written in the scratchpad and streamed out this way.

**Swizzles** (`0x38F370`–`0x38FCE8`): `tex_swizzle8_to32` (`0x38FCE8`, from `tex_convert_8bit`): for textures of power-of-two sizes up to 1024, page by page (128 × 64 PSMT8), the page copied into an 8 KB buffer, rearranged into its PSMCT32 layout (64 × 32 words; `0x38F798` with `0x38F480`, the tables at `0x44B5E0`–`0x44BD60`), and written back, so the texture can be uploaded as 32-bit; −1 for other sizes. `0x38FA20` (no callers) does the same for 4-bit pages (`0x38F510`, `0x38F370`).

**VU0** (`0x390EB0`–`0x391058`): `vu0_upload_microcode` (`0x390EB0`, from `gfx_init`): a VIF0 chain (CHCR 0x104) from `0x43C8A0`, waited for. For the collision's `0x3276C8`: `vu0_call16` (`0x390F68`: 16 qwords into vf1–vf16, `VCALLMSR` through `CMSAR0`), `vu0_vi1` (`0x391048`: `CFC2` vi1) and `vu0_read_results` (`0x390FD0`: ten results of three qwords from VU0 data memory 0x200, 0xA0 bytes apart). `0x391058` (no callers) sets an object's defaults ((0, 0), (1, 1) and a white at `+0x28`–`+0x3F`).

**Text** (ui.md, *Fonts*, has the 8-bit functions): `font_free` (`0x391210`), `font_free_atlas` (`0x391538`: the glyph array and the atlas texture, vtable `+0x194`), `font_load` (`0x391258`: `font:%24s` into `+0x64`, the file loaded, `font_load_glyphs`, the file freed), `font_printf` (`0x391798`: `vsprintf` into the static `0x5006A0`, then `font_draw`), and the 16-bit twins: `font_draw16` (`0x391980`: as `font_draw`, the shadow first one layer down, through `gfx_draw_glyphs16`), `font_measure16` (`0x391D40`: as `font_measure`), `font_wrap16` (`0x3921D0`: as `font_wrap`). The helpers: draw centred (`0x3924D0`, 16-bit: x − half the width), right-aligned (`0x3925B0` 8-bit, `0x392620` 16-bit: x − the width), a localised string's (`0x392548`, `0x392690`: the string by id through `0x318EE8`, drawn centred or right-aligned, released `0x317F88`), and `font_glyph_advance8` (`0x3926F8`: a character's advance as `font_glyph_advance` gives it, **but the character is a signed byte**, so codes 0x80–0xFF come out negative, below the first code, and give 0). `0x392B58` is an empty variadic function (spills its arguments, returns).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x386138` | `object_list_destroy` | read | No callers: each object of a list linked through `+0x08` deleted (vtable `+0x0C`, flags 3). |
| `0x386240` | `charmodel_fixup` | read | (above). |
| `0x386720` | `gfx_blend_bone_palette` | read | (above). |
| `0x386840` | — | read | vtable `+0x3B4`: the empty `0x369AB8`. |
| `0x388C68` | `gfx_remove_handlers` | read | vtable `+0x3BC` (from `0x228C00`): the vertical-blank handler removed (cause 2, `+0x5AC0`), DMAC 1 disabled and the VIF1 handler's id (`+0x5AC4`) removed **from channel 0** (it was added to channel 1 by `gfx_init`; `gfx_shutdown` does the same). render.md had thread and semaphore calls. |
| `0x38A770`, `0x38A7A0`, `0x38A900`, `0x38A960` | `irradiance_get_by_name`, `irradiance_find`, `irradiance_free`, `lightman_base_construct` | read | (above). |
| `0x38AA00`, `0x38AC48`, `0x38ACA8` | `bezier_man_destruct`, `bezier_man_free_caches`, — | read | (above). |
| `0x38C0E0` | `bezier_draw_wireframe` | read | (above); no callers. |
| `0x38D188`, `0x38D1B0` | — | read | (above). |
| `0x38D4B8` | `sparkles_draw_all` | read | (above). |
| `0x38DBF8` | `xform2d_point` | read | (above). |
| `0x38DD50`, `0x38DE38`, `0x38DFB8`, `0x38E138`, `0x38E288`, `0x38E3D0`, `0x38E5B0`, `0x38E790`, `0x38E8E0` | `ui_draw_rect`, … | read | The quads (above). |
| `0x38E9C8`, `0x38EDF8` | `plants_sway_tick`, `plants_sway_matrix` | read | *The graphics manager's methods*, above. |
| `0x38EE50`, `0x38EFB0`, `0x38F048`, `0x38F0B0`, `0x38F0E8`, `0x38F1B8`, `0x38F1F8` | `scratchring_config`, `scratchring_acquire`, `scratchring_acquire_load`, `scratchring_release_all`, `scratchring_release`, `scratchring_release_to`, `scratchring_skip` | read | (above). |
| `0x38F258`, `0x38F288`, `0x38F2B8`, `0x38F300` | `scratch_load`, `scratch_store`, `spr_wait_from`, `spr_wait_to` | read | (above). |
| `0x38F348`, `0x38F350` | — | read | A toggle's empty slot; its draw: `wp_debug_draw` (`0x2BB3E0`). |
| `0x38F370`, `0x38F480`, `0x38F510`, `0x38F798`, `0x38FA20`, `0x38FCE8` | —, —, —, —, `tex_swizzle4_to32`, `tex_swizzle8_to32` | read | (above). |
| `0x390770` | — | read | A toggle's method: the graphics vtable `+0x84` (empty in `PS2GraphicsMan`) with gp+0x13E8, and gp+0x13F0 cleared if set (a one-shot). |
| `0x390EB0`, `0x390F68`, `0x390FD0`, `0x391048`, `0x391058` | `vu0_upload_microcode`, `vu0_call16`, `vu0_read_results`, `vu0_vi1`, — | read | (above). |
| `0x391210`, `0x391258`, `0x391538`, `0x391798` | `font_free`, `font_load`, `font_free_atlas`, `font_printf` | read | (above). |
| `0x391980`, `0x391D40`, `0x3921D0` | `font_draw16`, `font_measure16`, `font_wrap16` | read | (above). |
| `0x3924D0`, `0x392548`, `0x3925B0`, `0x392620`, `0x392690`, `0x3926F8` | `font_draw_centred16`, `font_draw_loc_centred`, `font_draw_right`, `font_draw_right16`, `font_draw_loc_right`, `font_glyph_advance8` | read | (above). |
| `0x392B58` | — | read | An empty variadic function. |

## Corrections to other docs

- render.md, `0x364080`: not the frame's GS set-up but `draw_list_find_view` (a view block found or added).
- render.md, `0x369E78`/`0x369EA8`: the Morton code takes only the low 8 bits of each value, not 16.
- render.md, `0x366958` (`TempTex`): not a temporary copy for textures too big for the pool but the in-place conversion of a big 8-bit texture to the 32-bit upload layout (type 10).
- render.md, `0x371480`: not a GS-to-memory read but a GIF send with PATH3 unmasked; `0x371AD8`–`0x371E88` are DMA kickers and chain flatteners, and `0x492020`–`0x492060` are jump tables, not vtables.
- render.md, `0x381610`/`0x383560`: a line strip and its clipper, not a grid mesh's draw.
- render.md, `0x38D4B8`: the table's "the flush's end" is `sparkles_draw_all` (as its prose says).
- render.md, `0x388C68`: it removes the interrupt handlers; no thread or semaphore calls.
- render.md, `0x38EFB0`, `0x38F1B8` "a stack allocator": a ring of scratchpad buffers streamed to memory by DMA.
- render.md, *Textures*: "K −0xB9" holds only for textures whose header i16 at `+0x08` is 0; `tex_register_shape` sets K from it for the rest (above, *The world's textures*). ssh.md's "centre x" at `+8` is, for world textures, that factor.
- render.md, `0x38E9C8`: the Plants toggle for certain, and its sway applies only while a cinematic plays.

## For the port

- **Mipmap distances per texture**: ported (2026-10-12): `ssx3_formats::world::texture::mip_k` gives each texture's K, which the world's, the models' and the sky's materials pass to the shaders' `gs_lod` (`params.lod`; layer 7 per vertex).
- **Plants' sway in cinematics**: ported (2026-10-12, `ssx3-game`'s `world.rs`, `sway_matrices`, `sway_plants`). Bit 0 of `+0x92` is bit 16 of the instance word at 0x90 as the disc holds it (world.md: the 1,203 trees), so the trees sway while a NIS plays; the frame count is taken as the race's ticks (`docs/deviations.md`).
- **Rider blend weights**: the game merges each skinned vertex group's weights into an earlier near-identical list (`matrix_history_merge`, within 0.10/0.20/0.20) and scales the hundredths by 0.0099999998; `ssx3_formats::rider::mpf` divides by 100 and keeps every list as it is. Differences up to 0.2 in a weight are possible; not measured. Measured within single parts (2026-10-12): about one list in 10–40 merges, by 0.10–0.15; the history spans every part of a level in the model's slot order, and `matrix_history_similar`'s two-bone branch reads past the list (a third pair the history's slot or the file holds), so it isn't ported (`docs/deviations.md`).
- **Terrain grids' coordinates** (`ssx3_formats::world::patch`, `Patch::uv`, `lightmap_uv`): the game steps them by repeated addition of (R − L)/(n − 1) and the corners' differences (float drift of a few ulps), and sums the positions in VU0's order; the port interpolates by k/(n − 1). The lightmap's axes (v along the rectangle's x, u along y) agree with the port's.
- **Flags' grid mesh**: positions quantised to i16 of cm × 1.63835 and colours to RGBA 5551 (× 8 when unpacked: 1.0 → 248, 1.94 under MODULATE); check `ssx3-script`'s `FlagGroup` drawing against this.
- **Tube**: whether flex rails' tubes are drawn at all is open (no caller of `tube_draw` found); the port draws none.
- **Letterbox**: the screen window's mode 1 (an eighth off the top and bottom) exists; who sets it isn't traced. If cinematics use it, the port's cinematics need it.
- Nothing to port: GS memory paging (textures are always resident in the port), the scratchpad ring, the DMA kickers, dithering (the frame is 32-bit), the second context's register slip in `gs_group_reset` (expected invisible).

## Left

Every skimmed or unread function of the range now has a row here (360). Not traced: the setter of instance `+0x92` bit 0 (the sway), the caller of the screen window's mode 1, any caller of `tube_draw`, the textured branch of `gfx_draw_triangles` (whether anything uses it).

