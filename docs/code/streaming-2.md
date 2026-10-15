# Streaming, second pass: the UI framework's tail, the world's helpers, the block links, the movie stream

The functions in `0x3A42F8`–`0x3B0000` that [loading.md](loading.md) left skimmed (round of 2026-10-12): 225 functions, read as PLAN.md §4 asks (disassembled with the EE's quadword and MMI opcodes decoded, the larger ones decompiled; constants and gp words resolved; callers found with `code-calls`/`code-refs`; vtable slots mapped from the words that point at them). loading.md's prose stays the reference for the World, the cache, the locations, the pages, the reader and the block kinds; this doc adds what each remaining function does. A third of the range is not streaming at all but the tail of the UI framework ([ui.md](ui.md)), and the end of it is EA's movie library.

Vtables here are GCC 2's: an object's vtable pointer sits at `+0x08` (UI objects) or `+0x00`, and points two words before the first entry; each entry is 8 bytes (a s16 `this` adjustment, then the function). "Slot `+0xNN`" below is the offset of the function word, as [ui.md](ui.md) uses it.

## The UI framework's tail (`0x3A42F8`–`0x3A61D8`)

The classes and their vtables, found from the vtables' layout (two zero words, then the deleting destructor at `+0x0C`):

| Vtable | Class | Type id (`+0xB4`) |
|---|---|---|
| `0x494658` | the root interface (no fields), base of the functors | — |
| `0x494630` | a list node (`+0x00`/`+0x04` links, the vptr at `+0x08`) | — |
| `0x494608` | a list (head node `+0x00`, tail node `+0x0C`, the vptr at `+0x18`) | — |
| `0x494548` | the element base ([ui.md](ui.md), *Elements*) | — |
| `0x494508`, `0x494528` | functors: a group's activation and input passed to each child (`0x398188`, `0x3982E8`) | — |
| `0x494010` | `UIThread` (made by `ui_screen_play_thread`, `0x39C3C0`) | — |
| `0x493FE0`, `0x494038` | the screen, the state | — |
| `0x494418` icon, `0x494358` group, `0x494298` menu, `0x4941D8` pair, `0x494108` list box, `0x493EF8` text, `0x493E38` ([ui.md](ui.md)'s *scroll*), `0x493D78` progress, `0x493CB8` slider, `0x493BE8` scrolling text, `0x493B28` vector | the element types | 0x11, 0x10, 0x13, 0x15, 0x12, 0x17, 0x21, 0x19, 0x16, 0x20, 0x18 |

Nearly everything here is out-of-line copies of inline methods: bit-field getters and setters, constructors no one calls (each type's `ui_object_new` case builds its object inline), and the default methods the vtables share. Where a "function" in the coverage map is a run of such accessors, its row says what the run holds. Nothing here changes what [ui.md](ui.md) describes; its element flags (`+0x14`), state word (`+0x1C`) and each type's `+0x74` bits are confirmed by these accessors.

**The state's default methods** (`0x3A55F8`–`0x3A5690`, the base state vtable `0x494038` and 40–143 front-end state vtables at `0x467xxx`–`0x46Cxxx` each): `+0x24` setup: nothing; `+0x3C` the transition in: 0 (not done: the `.LUI` threads move the phase, ui.md); `+0x44` an input event: 0 (not taken); `+0x54` the transition out: 0; `+0x5C` end, `+0x74` before drawing, `+0x8C` a child's news, `+0x94` an object made, `+0x9C`: nothing; `+0xA4`, `+0xAC`, `+0xB4` (the menu's, pair's and list box's questions to the state): **0x101** (play the item's thread and the sound, ui.md, *Menus*); `+0xBC`, `+0xC4` (a message), `+0x84` (an event by name): 0.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3A42F8` | — | read | The root interface's deleting destructor (vtable `0x494658` at `+0x00`; `mem_free` on flag bit 0). The range also holds an inline list-node constructor (links to itself, vtable `0x494630`). |
| `0x3A4348` | `uinode_delete` | read | The list node's deleting destructor: the node vtable put back, the node unlinked (`uinode_unlink`), freed on bit 0. Then node accessors: `+0x00` and `+0x04` get and set. |
| `0x3A43B8` | `uinode_unlink` | read | `uilist_unlink` (`0x397290`) on the node; 23 callers (every destructor of a UI object). |
| `0x3A43D8` | `uilist_delete` | read | The list's deleting destructor: every element destroyed (`uilist_destroy_all`), both sentinel nodes unlinked, freed on bit 0. |
| `0x3A4450` | — | read | No caller (an inline copy): the element base's start, links to itself, vtable `0x494548`, the flags at `+0x14` initialised (`0x3A6098`). Then accessors: `+0x0C` (the anim) and whether it is set; `+0x14` bit 0 inverted; bits 0–7 of `+0x14` one by one. |
| `0x3A4538`, `0x3A4558`, `0x3A4578`, `0x3A4598`, `0x3A45B8` | — | read | The element base's slots `+0x24`, `+0x2C`, `+0x34`, `+0x3C`, `+0x44`: set flag bit 1, 2, 3, 4, 5 of `+0x14` to the argument ≠ 0 (in 9–12 vtables each). |
| `0x3A45D8` | — | read | Slot `+0x4C`: flag bit 6 (drawn). Then bit 7 set; `+0x18` (the owner's value) get and set; bit 0 set from the argument's bit 0. |
| `0x3A4648` | — | read | Slot `+0x5C`: the colour's 16 bytes copied to `+0x1C`. Then: the colour's address, the colour copied out, the z turn `+0x34` set and got (floats), the layer bits 8–12 got and set, the alignment bits 13–18 set and got, the hash `+0x38` set and got. |
| `0x3A4728` | — | read | Slot `+0x7C` (input) of the base and five types: 0, not taken. |
| `0x3A4730`, `0x3A4738` | — | read | Slots `+0x84` (refresh) and `+0x8C` (the base's draw): nothing. |
| `0x3A4740` | — | read | Slot `+0x94`: nothing. Then: the parent `+0x40` set and got; the place `+0x44`–`+0x4C` got and set (12 bytes); the scale `+0x50`–`+0x58` got and set; the screen `+0x5C`. |
| `0x3A4820`, `0x3A4850` | — | read | The input functor (vtable `0x494528`, made by the group's input `0x3982E8`): destructor; call (`+0x14`): the child's input (`+0x7C`) with the functor's `+0x04`; the child when it took it, else 0 (stops the walk at the first taker). |
| `0x3A4890`, `0x3A48C0` | — | read | The activation functor (vtable `0x494508`, made by `0x398188`): destructor; call: the child's activation (`+0x3C`) with `+0x04`, then 0 (every child visited). The range ends with the deleting destructor of vtable `0x46D9A0` (no reference) and three empty methods. |
| `0x3A4940`, `0x3A4988` | — | read | Icon constructors (no callers): the element, vtable `0x494418`, `+0x74`'s low nibble cleared (`0x21CD10`); the second also `+0x78` = −1, `+0x7C` = 0. |
| `0x3A49D0` | — | read | The icon's destructor (`+0x0C`): the element's destroy (`0x39F798`). |
| `0x3A49F8` | — | read | The icon's type id (`+0xB4`): 0x11. Then the icon's `+0x74` accessors (bit 0, bit 1 the flip, bits 2–3 the turns tested and bit 2 set), the texture `+0x7C` (set clears the page `+0x78` to −1), the page `+0x78` (set clears the texture), the size `+0x80`/`+0x84` got and set as a pair. |
| `0x3A4B08` | — | read | The icon's size from two floats (`$f12`, `$f13`) into `+0x80`, `+0x84`. |
| `0x3A4B30`, `0x3A4B78` | — | read | Group constructors (no callers): the element, vtable `0x494358`, the child list at `+0x74` (`0x397338`). |
| `0x3A4BB8` | — | read | The group's destructor: every child destroyed, the list's sentinels unlinked, the element's destroy. |
| `0x3A4C48` | — | read | The group's type id: 0x10. |
| `0x3A4C50`, `0x3A4C70`, `0x3A4C90`, `0x3A4CB0`, `0x3A4CD0` | — | read | The group's child list (`+0x74`): first, last, nth, push front, push back (`0x397390`, `0x3973A8`, `0x3973C0`, `0x397440`, `0x397460`). |
| `0x3A4CF0` | — | read | The group's and menu's `+0x14`: the functor's call (`+0x14`) on the group itself. |
| `0x3A4D20` | — | read | Their `+0x1C`: the functor on the group; when it answers 0, on the children in turn (`uilist_dispatch_1c`). |
| `0x3A4D80` | — | read | Menu constructor (no caller): a group, then vtable `0x494298`, `+0x90`'s low nibble cleared, the waiting selection `+0xA4` = 0xFF, `+0x95`–`+0x98`, `+0x9C`, `+0xA0` = 0. |
| `0x3A4DF0` | — | read | The menu's destructor: as the group's. |
| `0x3A4E80` | — | read | The menu's type id: 0x13. |
| `0x3A4E88` | — | read | The menu's accessors: `+0x90` initialised; its bits 1, 3 and 0 got and set; the selected item `+0x95`, the first shown `+0x98`, the count `+0x96` got and set; the focused element `+0xA0`. |
| `0x3A4F70`, `0x3A4FB8` | — | read | Pair constructors (no callers): the element, vtable `0x4941D8`, `+0x74`'s two bytes keep their top two bits (`0x3A5058`); the second clears the label and value and sets flag bit 1. |
| `0x3A5008` | — | read | The pair's destructor: its children's clean-up (`0x39B9C0`), the element's destroy. |
| `0x3A5050` | — | read | The pair's type id: 0x15. |
| `0x3A5058` | — | read | The pair's `+0x74` initialiser; then the label `+0x78` got. |
| `0x3A5080`, `0x3A50D8` | — | read | The pair's label (`+0x78`) and value (`+0x7C`) set: the old one destroyed (vtable `+0x0C` with 3) first; between them the value got. |
| `0x3A5128` | — | read | List box constructor (no caller): the element, vtable `0x494108`, `+0x74` initialised (`0x3A60F0`: bit 2 set, bits 2, 6, 7 kept), the 32 choices cleared (`0x3A6108`). |
| `0x3A51A8` | — | read | The list box's destructor: `ui_listbox_clear`, the element's destroy. |
| `0x3A51F0` | — | read | The list box's type id: 0x12. Then `+0x74` bits 0–1 (the font) set, bit 2 got. |
| `0x3A5308` | — | read | No caller: the start of a state's constructor (links, vtable `0x494038`, the state word 0x218 `0x3A6128`, its screens list at `+0x24`). Then the state's accessors: the id `+0x0C`, the engine `+0x10`, the pad `+0x14` (signed byte), the pads mask `+0x15`, `+0x18`; the phase (state word bits 8–13); bits 4, 5, 14, 15, 6, 7, 0, 3 got and set; bits 1–2 (open children) tested, got, set, incremented (mod 4) and decremented (when nonzero). |
| `0x3A55F8`, `0x3A5600`, `0x3A5608`, `0x3A5610`, `0x3A5618`, `0x3A5620`, `0x3A5628`, `0x3A5658`, `0x3A5660`, `0x3A5668`, `0x3A5670`, `0x3A5678`, `0x3A5680`, `0x3A5688`, `0x3A5690` | — | read | The state's default methods (above). `0x3A5628`'s range also holds the state's parent `+0x20` set and got, `+0x40` got, and `+0x44` (a signed byte) set and got. |
| `0x3A5698` | — | read | `UIThread`'s destructor (vtable `0x494010`): the node's put back, unlinked, freed on bit 0. |
| `0x3A56E8`, `0x3A5758` | — | read | Screen constructors (no callers; [fe-screens-3.md](fe-screens-3.md) lists them as users of `ui_flags16_init`): links, vtable `0x493FE0`, the flags `+0x14` (`ui_flags16_init`), the threads list `+0x18`, the root group built at `+0x40` (its vtable at `+0x48`) with its child list at `+0xB4`; the second also clears `+0x0C`, `+0x10`, `+0x34`–`+0x3C` and keeps the owning state at `+0xD0`. Then: the data's first word (`[+0x10]`), the 16-bit flags initialised again, `+0x14` bit 0 got and set. |
| `0x3A5840` | — | read | An object pushed onto the screen's list (`+0xB4`). Then: the root (`&+0x40`); the root's drawn bit (`+0x54` bit 6) set and got; the owner's engine (`[+0xD0]+0x10`); the owner. |
| `0x3A58B0` | — | read | Text constructor (no caller): the element, vtable `0x493EF8`, `+0x74` initialised (`0x3A6138`: bit 2 set, bits 0–2 and 7 kept). |
| `0x3A58F8` | — | read | The text's destructor: its lines freed (`0x3A0688`), the element's destroy. |
| `0x3A5940` | — | read | The text's type id: 0x17. Then `+0x74` bits 0–1 (the font) set, bits 2–6 got. |
| `0x3A59B8`, `0x3A59D8`, `0x3A5A18`, `0x3A5A38` | — | read | The text's slots `+0xBC`, `+0xC4`, `+0xD4`, `+0xDC`: `+0x74` bit 2 (shadow), 3, 5, 6 (first line only) set. `0x3A5A38`'s range: the shadow colour (16 bytes to `+0x78`), the greyed colour (to `+0x88`), the key `+0xB0` got. |
| `0x3A5AB0`, `0x3A5AF0` | — | read | Constructors (no callers) of the type-0x21 element (vtable `0x493E38`): the second clears `+0x74`–`+0x88`, `+0xC0`–`+0xC8` and the two strings at `+0x8C` and `+0xA5`. |
| `0x3A5B50` | — | read | Its type id: 0x21. Then setters of `+0x74`, `+0x78`, `+0x7C`, `+0x80`, `+0x84`, `+0x88`. |
| `0x3A5B88`, `0x3A5BD8` | — | read | Its two strings (`+0x8C`, `+0xA5`): copied (`strcpy` `0x4162E4`) when shorter than 25 characters (`strlen` `0x416400`), else emptied. Then `+0xC0` got. |
| `0x3A5C30`, `0x3A5C70` | — | read | Progress bar constructors (no callers): the element, vtable `0x493D78`; the second clears `+0x74`–`+0x84`. |
| `0x3A5CB8` | — | read | The progress bar's type id: 0x19. Then the back `+0x74` set, the bar `+0x78` set, the value `+0x7C` got, the maximum `+0x80` set. |
| `0x3A5CE0`, `0x3A5D20` | — | read | Slider constructors (no callers): vtable `0x493CB8`; the second clears `+0x74`–`+0x80`, `+0x88`, `+0x8C`. |
| `0x3A5D70` | — | read | The slider's type id: 0x16. Then `+0x74` got and set, `+0x78`, `+0x88`, `+0x8C` set. |
| `0x3A5DA0` | — | read | Scrolling text constructor (no caller): vtable `0x493BE8` (its load is `ui_scrolltext_load`), `+0x74` initialised (`0x3A6150`), its line list at `+0x8C`. |
| `0x3A5DF0` | — | read | Its destructor: `ui_scrolltext_clear`, the line list destroyed, the element's destroy. |
| `0x3A5E80` | — | read | Its type id: 0x20. Then `+0x74` bits 1–2 set, bits 3 and 4 got. |
| `0x3A5EC8`, `0x3A5EE8` | — | read | Its slots `+0xBC` (bit 3, the shadow; [ui.md](ui.md)) and `+0xC4` (bit 4). `0x3A5EE8`'s range: the colour to `+0x78`. |
| `0x3A5F30`, `0x3A5F50`, `0x3A5F70`, `0x3A5F90`, `0x3A5FB0` | — | read | Its line list (`+0x8C`): first, last, nth, push front, push back. `0x3A5FB0`'s range: `+0x74` bit 0 set and got, a colour to `+0xA8`, `+0xB8` set, the u16s `+0xC6` (set, got), `+0xC8` (got), `+0xC4` (set, got). |
| `0x3A6048` | — | read | Vector constructor (no caller): vtable `0x493B28`, `+0x74` initialised (`0x3A6168`: bits 0, 1 and 17 up cleared). |
| `0x3A6090` | — | read | The vector's type id: 0x18. |
| `0x3A6098` | — | read | The element flags' initial value: bits 0, 1, 3, 6 set, 2, 4, 5, 7 and the layer cleared, the alignment 0x12000 (bits 13 and 16): **0x1204B**, as [ui.md](ui.md) has it. |
| `0x3A60F0`, `0x3A6138`, `0x3A6150`, `0x3A6168` | — | read | The `+0x74` bit-field initialisers of the list box, text, scrolling text and vector (above). |
| `0x3A6108` | — | read | A list box choice cleared (four words and the byte `+0x10`). |
| `0x3A6128` | — | read | The state word's initial value, 0x218 (phase 2, drawn, entering again; ui.md). |
| `0x3A6198`, `0x3A61B8` | — | read | The UI unit's static constructor and destructor (from `.ctors`/`.dtors`, `0x43CAC8`, `0x43CB0C`): `0x3A3A98(1 or 0, 0xFFFF)`. |

## The World's helpers and the block memory's small parts (`0x3A6330`–`0x3A8CD0`)

The script data's accessors go World → script cache (`+0x04`) → its location slots (`+0x04`, 0xC bytes each) → the slot. **A slot's state is 3 once its block is linked**: `wscript_location_attach` sets 2 and `scripts_block_link` sets 3 when it is done (`0x3ACC50`), and every accessor below answers 0 unless the state is 3. ([loading.md](loading.md) lists only 0, 1, 2.)

**The section allocator's pools** (loading.md, *Block memory*): a pool (`worldmem_pool_init`) is `+0x00` the memory manager's pool type, `+0x04` the block count, `+0x08` free blocks, `+0x0C` the block records (0x18 each: `+0x00` the memory, `+0x10` in use, `+0x14` the next free), `+0x10` the free list's head. A section allocator: `+0x00` its pool, `+0x04` a size, `+0x08` its block count, `+0x0C` its first block (chained through `+0x14`), `+0x10`.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3A6330` | `world_reset_instance_flags_call` | read | From `gamemodule_enter` (`0x230040`): `world_reset_instance_flags` on the World. |
| `0x3A66F8`, `0x3A6728`, `0x3A6758`, `0x3A6788`, `0x3A67B8`, `0x3A67E8` | `world_loc_startups`, `world_loc_startup_count`, `world_loc_records40`, `world_loc_records40_count`, `world_loc_challenges`, `world_loc_challenge_count` | read | `(world, location)`: the location slot's accessor `0x3AD7D0`, `0x3AD800`, `0x3AD830`, `0x3AD860`, `0x3AD890`, `0x3AD8C0`: the block's `+0x10`, `+0x14`, `+0x28`, `+0x2C`, `+0x20`, `+0x24` ([scripts.md](scripts.md)'s table: the startup scripts and their count, the 0x40-byte records, the challenges). Callers: the scripts' start (`0x309C40`, the startup scripts), `0x308908` (the 0x40 records), `0x308988` and `0x308AE0` (the challenges). |
| `0x3A6818`, `0x3A6828` | — | read | `(?, object)`: `[[object+0x88]+0x0C]+0x08`, the same in both (an instance's collision entry's word; from `0x334350` and `0x35DA38`, [scripts.md](scripts.md)). |
| `0x3A6850` | — | read | `(object, i)`: `[[object] + 4·i]`, a word of the table its first word points to (from `0x334350`; loading.md's "the table at the World's `+0x00`"). |
| `0x3A6868` | `world_script_by_id` | read | `(world, &id)`: the id's low byte the location, the rest the index: that slot's script (`0x3AD7A0`: the block's `+0x3C` table), 0 unless linked. From the scripts (`0x309898`, `0x3099B0`, `0x309A48`, `0x309D88`). |
| `0x3A7210` | `worldmem_pool_destroy` | read | Each block's memory freed, the records freed, the pool freed on bit 0 (from `worldmem_delete`). |
| `0x3A72B8` | `worldmem_pool_take` | read | The free list's head taken, marked in use, the free count down (from `worldmem_section_alloc`). |
| `0x3A72E0` | `worldmem_pool_give` | read | A block back on the free list, not in use, the count up. |
| `0x3A7300` | `worldmem_section_init` | read | `(alloc, pool, size)`: the fields above cleared. |
| `0x3A7320`, `0x3A7368` | `worldmem_section_delete`, `worldmem_section_release` | read | Every block of the allocator given back to its pool (`worldmem_pool_give`), then freed on bit 0. |
| `0x3A75F8` | `worldmem_delete` | read | The memory manager's destroy (from `worldcache_close`): its three pools destroyed, last first; freed on bit 0. |
| `0x3A76E8` | `worldmem_location_close` | read | `(manager, slot)`: the slot's section allocator deleted and the slot (`+0x3C` + 4·slot) cleared (from `worldcache_location_close`). |
| `0x3A7780` | `hullpage_delete` | read | The page record's block list freed, `+0x04` cleared, freed on bit 0 (from `hullpage_unload`). |
| `0x3A78D0` | `blocktable_delete` | read | The entries freed, the table freed on bit 0. |
| `0x3A7988` | `worldcache_delete` | read | From `world_delete`: `worldcache_close`, the reader's and the zone manager's destroys; freed on bit 0. |
| `0x3A7AE0` | `worldcache_reset` | read | From `world_open`: `worldcache_close`, then the handler `+0x3E8`, the index `+0x00` and the page count `+0x3EC` cleared. |
| `0x3A8518` | `hullpage_drop_least` | read | No caller: among the pages loaded or freeing (states 3, 4), unpinned, the one with the lowest priority below 1.0 is unloaded at once (`hullpage_unload`, state 0). Not reached in play. |
| `0x3A8B08` | `zones_delete` | read | The zone manager's destroy: `0x3A8CD0` (empty), freed on bit 0. |
| `0x3A8CD0` | — | read | Empty. |

## The block handler's base and link methods (`0x3A9E40`–`0x3AC058`)

The handler (`cPS2ChunkResolve`, vtable `0x494A00`; base `0x494AC0`, which has no load or unload, `0x411120`) resolves a block's references in place. **A reference** is a u32 `location | index << 8`: the location's block table (`[[[handler]+0x00]+0x08]` + 4·location, the World's cache's tables), the kind's entries (`+0x04` + 8·kind), the entry's upper 24 bits × 4: the address, or 0 when the table or the block is missing. An offset of −1 becomes 0, or the shared null object `0x4FEBA0` where a struct is expected. Each method returns 1.

| Slot | Method | What it does |
|---|---|---|
| `+0x2C` | models (`0x3AB990`; the base's `0x3A9F40`) | `+0x08`, `+0x0C` made pointers; the material references in the `+0x0C` list (a count then the references) resolved as kind 0; then `+0x34` on the model, then `0x3ABA70` |
| `+0x34` | a model's objects (`0x3A9F88`) | for each of `+0x04` objects of 0x10 bytes at `+0x08`: `+0x04` made a pointer and handed to `+0x3C`; `+0x0C` a pointer (or `0x4FEBA0` for −1); `+0x08` made a pointer and handed to `+0x5C` |
| `+0x3C` | an object's meshes (`0x3AA070`) | `+0x20` made a pointer; each of `+0x1C` words made a pointer and handed to `+0x44` |
| `+0x44` | a mesh (`0x3AD798`) | nothing (1) |
| `+0x4C` | a material (`0x3AA2A8`) | loading.md's kind 0 |
| `+0x54` | material lists (`0x3AA2D0`) | `(handler, n, list)`: n lists, each a count and that many kind-0 references, resolved in place |
| `+0x5C` | `chunkresolve_link_model_objects` (`0x3AA380`, read in loading.md) | as `+0x3C` but each word to `+0x64` |
| `+0x64` | (`0x3AA428`) | `+0x04` made a pointer |
| `+0x6C` | instances (`world_instance_link`, `0x3ABDF8`; the base's `0x3AA440`) | the base's: the model reference `+0x80` resolved as kind 2 through the table's `+0x14`, its `+0x0C` copied to `+0x94`, `+0x8C` cleared |
| `+0x74` | particle models (`0x3AA118`) | `+0x08` made a pointer and handed to `+0x7C` |
| `+0x7C` | a particle model's objects (`0x3AA158`) | as `+0x34`, through `+0x84` and `+0x5C` (with 0) |
| `+0x84` | (`0x3AA238`) | `+0x20` made a pointer |
| `+0x8C` | particle instances (`0x3AA250`) | the model `+0x64` resolved as kind 4 (table `+0x24`), `+0x84` cleared |
| `+0x94` | splines (`0x3AA4B0`) | `+0x24` = the segments at `+0x30` (0x90 each, count `+0x20`); each segment's `+0x60` and `+0x64` offsets (−1: 0) made pointers, `+0x68` the spline |
| `+0x9C` | collision (`0x3AA558`) | `+0x04`, `+0x08`, `+0x0C` made pointers (−1: 0). Type 3 (u16 `+0x00`): `+0x02` collision objects of 0x140 bytes at `+0x0C` built (`collobj_new` `0x32C008`), then each set up from the data at `+0x04` (`0x327870`, with the handler's `+0x04`, a stride each returns); type 1: the list `+0x08` filled with `+0x02` records walked from `+0x04`, each record's `+0x04`–`+0x10` made pointers and the next found 16 × its u16 `+0x00` past `+0x10`'s target |
| `+0xA4`, `+0xAC` | halos, lights (`0x3AA728`, `0x3AA7A0`) | read in loading.md |
| `+0xB4` | (`0x3AA7F8`) | a light accepted: not flag 0x100 in `+0x0C`, and `+0x10` 1 or 2 (spot, point) — the test loading.md describes under kind 6 |

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3A9E40` | `chunkresolve_base_init` | read | The base constructor (from `chunkresolve_new`): vtable `0x494AC0`, `+0x00` cleared, `+0x04` = a static default (`0x508950`, 0x130 bytes, rebuilt by each construction (gp+0x29F8 marks the first): cleared, `+0x08` and `+0x0C` −1, 24 records of 0xC from `+0x10` of (1000.0, 0.5, u16 0, u16 −1), and `+0x04`'s high half set to 3: a default material, presumably). |
| `0x3A9F40` | — | read | The base's `+0x2C` (models): `+0x08`, `+0x0C` made pointers, then `+0x34`. |
| `0x3A9F88`, `0x3AA070`, `0x3AA118`, `0x3AA158`, `0x3AA238`, `0x3AA250`, `0x3AA2A8`, `0x3AA2D0`, `0x3AA428`, `0x3AA440`, `0x3AA4B0`, `0x3AA558`, `0x3AA7F8` | `chunkresolve_link_model_part`, `…_link_object_meshes`, `…_link_pmodel`, `…_link_pmodel_part`, `…_link_pmodel_object`, `…_link_pinstance`, `…_link_material`, `…_link_material_lists`, `…_link_mesh`, `…_link_instance_base`, `…_link_spline`, `…_link_collision`, `…_light_accepted` | read | The methods in the table above (in both vtables). |
| `0x3AA380` | `chunkresolve_link_model_objects` | read | Slot `+0x5C`: `+0x20` made a pointer, each of `+0x1C` words made a pointer and handed to `+0x64` (loading.md names it). |
| `0x3AA830` | — | read | No reference: a size from a record: (`+0x14` × `+0x18`) / the argument, then by the byte `+0x64`: 1 that × 100, 2 its square root × 100, 3 its cube root (`expf(logf(x) × 1/3)`, gp−0x23BC) × 100, else 1e7 (gp−0x23B8). |
| `0x3AB990` | `chunkresolve_link_model` | read | `+0x2C`, models (above). |
| `0x3ABA70`, `0x3ABAA0`, `0x3ABB10` | `world_model_link_vif`, `…_objects`, `…_meshes` | read | The model's `+0x24` made a pointer, then for each object (`+0x04` × 0x10 at `+0x08`) with a `+0x04`, each of its `+0x1C` meshes (`+0x20`) through `world_model_link_mscal` with the index ([render.md](render.md), *Models*). |
| `0x3AC058` | `world_instance_link_chain` | read | Read in [render.md](render.md) (loading.md's table still lists it as skimmed). |

## The world-script cache's small parts (`0x3AC318`–`0x3ACCE8`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3AC318` | `wscache_new` | read | `(cache, world)`: `+0x00` the World, `+0x04` cleared, one location slot (`wscache_set_locations(…, 1)`); from `world_new`. |
| `0x3AC440` | `wscache_delete` | read | Each slot destroyed (`0x3AC5C0`, last first), the array freed, gp+0x1738 cleared, freed on bit 0. |
| `0x3AC4D0` | `wscache_poll_all` | read | `wscript_file_poll` on every slot (no caller: the `.ssf` path). |
| `0x3AC530` | `wscache_open_file` | read | `wscript_file_open` on a slot (no caller). |
| `0x3AC588` | `wscache_block` | read | A slot's block (`+0x08`); from the scripts (`0x307D60`, `0x307E40`, `0x30B838`, `0x30BA48`). |
| `0x3AC5A0` | `wscache_slot_init` | read | State 0, owned 0, the handle −1, the block 0. |
| `0x3AC5C0` | `wscache_slot_delete` | read | The block freed unless the stream owns it (`+0x02`); freed on bit 0. |
| `0x3AC7E0` | `wscache_slot_clear` | read | The same without freeing the slot: the block freed unless owned, cleared, state 0 (from the scripts' `0x308D08`, a location unloaded). |
| `0x3ACCD8`, `0x3ACCE8` | — | read | The GameModule's `+0x84` (the section manager) and its `+0x8C` (the vis curtains' occluder manager, [render.md](render.md)); from the block handler's kinds 11 and 16. |

## The rest of the area (`0x3ACD80`–`0x3AD9E0`)

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3ACD80` | — | read | `0x2E2510` (an effects hook, [effects.md](effects.md)); from the halo link `0x3AA728`. |
| `0x3ACDA0` | — | read | A variadic print stub: its arguments spilled, nothing done. |
| `0x3ACDE0` | `streaming_static_init` | read | The unit's static initialiser (`0x3AD8F0` from `.ctors`, with 1, 0xFFFF): **56 vectors at `0x508A80`–`0x508DF0`** (four floats each; mostly 0, 0.5 and 1.0 with values from gp−0x23B4…−0x22A4 between 0.0004 and 0.994; nothing else refers to them by address); gp+0x2A00–+0x2A70 fifteen words of 0, 0x101 … 0xD0D (a byte repeated, n | n << 8); and **the three VIF snippets** [render.md](render.md) names: `0x508E00`, `0x508E10`, `0x508E20` each a quadword whose last word is `MSCAL` 0x480 (1152), 0x44E (1102), 0x459 (1113), the rest 0. |
| `0x3AD768` | — | read | The base handler's deleting destructor (vtable `0x494AC0`). |
| `0x3AD798` | — | read | Slot `+0x44` (a mesh): returns 1. |
| `0x3AD7A0` | `wscript_loc_script` | read | `(slot, index)`: with the slot linked (3), the block's `+0x3C`[index], else 0. |
| `0x3AD7D0`, `0x3AD800`, `0x3AD830`, `0x3AD860`, `0x3AD890`, `0x3AD8C0` | — | read | `(slot)`: with the slot linked and a block, the block's `+0x10`, `+0x14`, `+0x28`, `+0x2C`, `+0x20`, `+0x24`; else 0. |
| `0x3AD8F0` | — | read | The static constructor calling `streaming_static_init`. |
| `0x3AD910`, `0x3AD958` | `av_stream_new_video`, `av_stream_new_av` | read | From `movie_player_open`: `+0x60` cleared, `av_stream_init` with the file opened by name (`+0x18` 0) and one buffer, or two buffers and an audio file. |
| `0x3AD9A8`, `0x3AD9E0` | — | read | No callers: the same from a handle, and from memory (`+0x18` 2). |

## The movie stream (`0x3ADE50`–`0x3B0000`)

EA's AV library (`AV::VideoStreamBuffer`, `AV::AudioStreamBuffer`, `AV::audiobuff` at `0x494B88`…), under `movie_player_*` ([loading.md](loading.md), *Movies*). The allocator is a pair of function pointers at `0x508E30` (allocate) and `0x508E34` (free).

**The stream's clock is a speed-scaled timer**, not the bare EE timer: the object at `+0x5C` keeps the timer's last reading (`+0x00`), an accumulated count (`+0x08`, u64) and a speed (`+0x10`, 12-bit fixed point, 0x1000 = 1). Setting the speed (`av_stream_set_speed`, `0x3AE3D8`) first adds the time since the last reading × the old speed, so the clock runs at the speed set and **stops while the speed is 0**. `av_stream_clock_ms` (read in loading.md) brings the count up to date (`0x42E108`) and gives it × 1000 / the timer's rate (`0x3E4BF0`). `movie_player_begin` sets speed 0 (`av_stream_pause`) before the first frame is taken and 1 (`av_stream_play`) once the audio starts; the NIS video player's draw (`nis_video_draw` `0x283820`, through `0x2534B8`/`0x253518`) pauses and resumes it.

**Captions** (unused): a tab-separated table parser and its lookup are linked but nothing calls them. The table's first line names the columns among `FRAME`, `STRINGID`, `X`, `Y`, `WIDTH`, `HEIGHT`, `JUSTIFY_X`, `JUSTIFY_Y`, `SHAPE`, `A`, `R`, `G`, `B` (case-insensitive); each later line is one caption of 0x34 bytes, starting as a copy of the one before: `+0x00` x (32), `+0x04` y (350), `+0x08` width (600), `+0x0C` height (50), `+0x10` the string id (−1), `+0x14` the frame (−1), `+0x18`/`+0x1C` the justification (2; `RIGHT` 0, `TOP` 1, `CENTER` 2, `LEFT` 3, `BOTTOM` 4), `+0x20` the shape (0), `+0x24`–`+0x27` A, R, G, B (255). A stream's `+0x70` table is searched by the frame (`+0x44`) or the rounded position (`+0x48`) when `+0x74` is clear.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3ADE50` | `av_stream_delete` | read | From the movie player's destroy (`0x252FC0`): the object at `+0x64` destroyed (its vtable `+0x0C` with 3), the audio (`av_audio_delete`), the clock freed, both chunked readers closed (`0x3E0578`, `+0x30`, `+0x34` when a second), the two filters `+0x20`, `+0x28` released (their release function asked of `0x3DE478`), the buffers `+0x04`, `+0x08` freed, itself on bit 0. |
| `0x3AE268` | `av_stream_caption` | read | The caption now (above); 0 with no table. Called by nothing. |
| `0x3AE3D8` | `av_stream_set_speed` | read | The speed (clamped to 0x4000) to the audio (`av_audio_set_speed`) and to the clock (above); returns 0. Called by `av_stream_start` (its tail) and the two below. |
| `0x3AE488`, `0x3AE4A8` | `av_stream_pause`, `av_stream_play` | read | Speed 0, speed 0x1000. From `movie_player_begin` (`0x253090`) and `0x2534B8`, `0x253518` (the NIS video). |
| `0x3AE4C8` | — | read | No caller: the audio's `0x3B79C0` with the argument (`av_audio_set_volume`, presumably). |
| `0x3AE620` | `av_stream_read_video` | read | The video reader's callback (`0x3AE808`): for each chunk the reader has (`0x3E0E30`, then `0x3E5510(0)`): its tag (big-endian) tested as a video chunk (`0x3B0D40`; 3 a first chunk); not video: handed back (`0x3E0F38`) and the next. Video: a 0xC-byte record (`AV::VideoStreamBuffer`, `0x3B0270`) with the chunk, its payload (after 4 or 8 bytes) and its size (big-endian); with no codec yet (`+0x14`) and a first chunk, the codec made (`0x3B0CF0`, `0x3B0048`) unless that answers 2 (`0x3B0088` otherwise). Stops at the reader's end (`0x3E1080`). |
| `0x3AE808`, `0x3AE830`, `0x3AE870` | `av_stream_read_cb`, `av_stream_release_chunk`, `av_stream_release_cb` | read | The callbacks given to the codec: read the next frame's chunk; give a chunk back to the reader and free its record. |
| `0x3AE980` | `av_audio_delete` | read | The audio voice stopped (`0x3B7388`) and its buffer freed; freed on bit 0. |
| `0x3AE9E8` | `av_audio_set_speed` | read | With a voice (`+0x0C` ≠ −1), under the sound lock (`0x3B53F0`/`0x3B5428`), `0x3B7B08(voice, speed)`. |
| `0x3AEA48` | `av_audio_start` | read | From `av_stream_start`: with a voice (`+0x10`), `0x3B78D0(voice, 0)` under the lock. |
| `0x3AEA98` | — | read | With a voice, `0x3B79C0(voice, value)` under the lock. |
| `0x3AEAF8` | `av_audio_finished` | read | From `av_stream_status`: the voice's info (`0x3B7698`, `0x3B7790`); 1 when its state word (`+0x08`) is 0, 0 on an error. The range also holds an empty caption table's init. |
| `0x3AEB70` | `av_caption_table_delete` | read | No caller: the records' array freed, the table cleared, freed on bit 0. |
| `0x3AEC18` | `av_caption_table_new` | read | No caller: `(table, n, x, y, width, height)`: n default captions, frame 0 for the first, each its index as string id. Its range: the nth caption (0 past the count). |
| `0x3AEDA8` | `av_caption_find` | read | `(table, frame)`: a binary search on `+0x14`, the caption in force (the last starting at or before the frame, clamped to the table). Then the count. |
| `0x3AEE50` | `av_caption_skip_space` | read | `(&text, &len)`: past the characters the ctype table (`0x4995F1`) marks as space (bit 8). |
| `0x3AEEC8` | `av_caption_strcmp_nocase` | read | Compares two strings ignoring case (ctype bit 1 upper → + 0x20). |
| `0x3AEF78` | `av_caption_justify` | read | The justification word up to the next tab or CR (cut there and put back): its index among the five names (`0x494C00`) → `0x494C18`'s 0–4, or −1. |
| `0x3AF0B0` | `av_caption_int` | read | A decimal number (`strtol` `0x41E5D0`) up to the next tab or LF; 1 when one was read. |
| `0x3AF1C0` | `av_caption_column` | read | After the spaces, which of n column names the text starts with: its index (the text advanced past it), or −1 and the text emptied. |
| `0x3AF340` | `av_caption_parse` | read | `(table, text, len)`: the header line's columns, then one caption a line (above); a column missing keeps the previous line's value. |
| `0x3AFE90` | `av_caption_init` | read | The default caption (above). |
| `0x3AFEF8`, `0x3AFF00`, `0x3AFF08`, `0x3AFF10`, `0x3AFF18`, `0x3AFF20`, `0x3AFF28`, `0x3AFF30`, `0x3AFF38`, `0x3AFF40`, `0x3AFF48`, `0x3AFF50`, `0x3AFF58` | — | read | The caption's setters: `+0x00`–`+0x20` (words), `+0x24`–`+0x27` (bytes). |
| `0x3AFF60` | — | read | A small object's constructor (vtable `0x456490`, two words cleared), from `0x3B02C0`. |
| `0x3AFF80`, `0x3AFFF0` | — | read | The constructor and deleting destructor of the decoder's front object (vtable `0x4564A8` at `+0x18`): `0x3B0288` on `+0x04`, 16 bytes of parameters copied to `+0x04`, `+0x00` and `+0x14` cleared; the destroy `0x3B0088`, freed through `0x508E34`. |

## What other docs have wrong

- loading.md, *The world-script cache*: a location slot's states are 0, 1, 2 and **3, linked** (`scripts_block_link`); the script accessors need 3.
- loading.md's table: `0x3AE3D8`–`0x3AE4C8` are the speed (`av_stream_set_speed`), pause, play and an unused audio call, not "prefill, audio start, play, pause"; `0x3AC058` is read ([render.md](render.md)). *Its clock*'s "the EE timer in milliseconds" is the stream's own clock, which stops while paused (above).
- loading.md's *The memory manager*: a section allocator's block list is chained through the block record's `+0x14` (its "next free").

- **Rows this doc supersedes**: loading.md's skimmed rows in `0x3A42F8`–`0x3B0000` (`0x3A42F8`–`0x3A61B8`, `0x3A6330`, `0x3A66F8`–`0x3A6828`, `0x3A6850`, `0x3A6868`, `0x3A7210`–`0x3A7368`, `0x3A75F8`, `0x3A76E8`, `0x3A7780`, `0x3A78D0`, `0x3A7988`, `0x3A7AE0`, `0x3A8518`, `0x3A8B08`, `0x3A8CD0`, `0x3A9E40`–`0x3AA830`, `0x3AB990`–`0x3AC058`, `0x3AC318`, `0x3AC440`–`0x3AC5C0`, `0x3AC7E0`, `0x3ACCD8`, `0x3ACCE8`, `0x3ACD80`–`0x3AD798`, `0x3AD7A0`–`0x3AD8F0`, `0x3AD910`–`0x3AD9E0`, `0x3ADE50`, `0x3AE268`, `0x3AE3D8`–`0x3AE4C8`, `0x3AE620`–`0x3AFFF0`): `code-map` takes the first file's row for an address, and loading.md sorts first, so those rows keep the old status until they go.

## For the port

- **`ssx3_fx::stream`** keeps none of the block memory (loading.md's deviation stands); nothing here changes what it models. `hullpage_drop_least` (`0x3A8518`) is unreachable.
- **`ssx3-game`'s `ui/movie.rs`**: the movie's clock should stop while the stream is paused (speed 0) and resume where it stopped. The boot movies never pause, so only the NIS video player's pause (`0x2534B8`) would show it; the gap between `movie_player_begin`'s pause and its play is a few calls, not time.
- The caption parser is unused by the game; nothing to port.
- The UI tail's constants (type ids, `0x1204B`, `0x218`, the state's default answers 0x101) are what `ssx3_hud::ui` already uses.

## Left

Nothing in the range is left skimmed. Not followed: what reads the 56 vectors at `0x508A80` (no reference by address) and gp+0x2A00…; the codec factory's own methods (`0x3B0048`–`0x3B0348`, the movies area).
