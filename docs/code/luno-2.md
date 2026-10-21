# The luno area, second pass: tables, the call, the game manager's set-up and the UI states' copies

The functions in `0x220000`–`0x22C000` that [gameflow.md](gameflow.md) (*The Luno VM's set-up*) and [scripts.md](scripts.md) (*The virtual machine*) left skimmed (round of 2026-10-12): 115 functions, each decompiled or disassembled from the ELF, gp words and strings resolved, callers found with `code-calls`/`code-refs`. Little of the area is the VM: it also holds the out-of-line copies of the front end's and overlays' state constructors, the SSX game manager's set-up and shutdown, and the 2D crowd's list.

## The UI states' out-of-line constructors (`0x220D80`–`0x222408`)

As in [fe-screens-4.md](fe-screens-4.md) (*The front end's tail*): the compiler emitted a copy of each inlined constructor, which nothing calls (`code-refs` finds no reference to any of them), and the deleting destructor, which is the vtable's `+0x0C`. A constructor calls `uistate_new(this, 0)` (`0x39DDF0`) or the memory card base (`fe_memcard_base_new` `0x1D53F8(this, 0, 0)`), then stores the class's vtable at `+0x08`. Two families:
- **Front-end states**, built for real in the lodge's code: the destructor puts the light states' parent vtable `0x46CD10` back and calls the base destroy (`0x39DEE0`).
- **Overlays** (`cOVStateOverlay`, built for real by `ov_open` `0x20AB98`, [ui.md](ui.md)): the constructor first stores the overlay base's vtable `0x474A48` and its fields: `+0x98` the id (the argument, or 0 in the copy without one), `+0x48`, `+0x4C`, `+0x54` 0, `+0x58` the halfword at `0x4A1A08`. The pause menus also clear `+0xC4`; the online error (39) sets `+0x9C` and `+0xA0`. Most overlays have two copies, one taking the id and one not; the second copy of 29, 30 and 33 also runs the extra set-up `ov_open` runs for them (`0x1F7590`, `0x1F7780`, the map object's constructor `0x200700`). The destructor puts `0x474A48` back and calls `0x39DEE0`.

`ov_open`'s ids by vtable, read from its compare chain (`bne s1, …` at `0x20ABC4`–`0x20BA60`): 1–6 `0x472CD8`, `0x472C00`, `0x472B28`, `0x472A50`, `0x472978`, `0x4728A0` (the pause menus), 7 `0x4727C8`, 8 `0x472490`, 9 `0x4723B8`, 10 `0x473CC8`, 11 `0x473BF0`, 12 `0x473A40`, 13 `0x473968`, 14 `0x4747C0`, 15 `0x473110`, 16 `0x471D48`, 18 `0x4746E8`, 20 `0x472208`, 21 `0x4722E0`, 22 `0x473B18`, 23 `0x474610`, 24–28 `0x474538`, `0x474460`, `0x474388`, `0x4742B0`, `0x4741D8`, 29 `0x4732C8`, 30 `0x4731F0`, 31 `0x4733A0`, 32 `0x472F60`, 33 `0x473038`, 35 `0x473890`, 38 `0x474100`, 39 `0x4726F0`, 40 `0x472E88`; 17, 19, 34, 36 and 37 are built by their own constructors. Three classes here are built by no one: `0x472DB0` (a pause menu: its setup `+0x24` is `ov_pause_setup` `0x1F81B0`), `0x471E20` (setup `0x200260`) and `0x471AE8` (setup `0x20E980`).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x220D80`, `0x220DB8` | — | read | The lodge (`fe_lodge_new` `0x1F3748`, vtable `0x4736E8`): constructor copy, destructor. |
| `0x220DE0`, `0x220E18` | — | read | The lodge's rider details (id 40, `0x473618`). |
| `0x220E40`, `0x220E78` | — | read | Buying attributes (id 41, `0x473548`). |
| `0x220EA0`, `0x220ED8` | — | read | The career stats (`fe_careerstats_new` `0x1F54F8`, `0x473478`). |
| `0x220F28`, `0x220F00` | — | read | Overlay 31 (`0x4733A0`, the lodge after the results): copy, destructor. |
| `0x220F90`, `0x220FF0`, `0x221060` | — | read | Overlay 29 (`0x4732C8`, `63bc_start`): the two copies (the second with `0x1F7590`), destructor. |
| `0x221088`, `0x2210E8`, `0x221158` | — | read | Overlay 30 (`0x4731F0`, `90bc_fail`; the second copy with `0x1F7780`). |
| `0x2211A8`, `0x221180` | — | read | Overlay 15 (`0x473110`, the top times). |
| `0x221210`, `0x221270`, `0x2212E0` | — | read | Overlay 33 (`0x473038`, the transport map; the second copy builds the map object, `0x200700`). |
| `0x221308` | — | read | Empty: overlay 33's vtable `+0x6C`. |
| `0x221310`, `0x221398`, `0x221420` | — | read | Overlay 32 (`0x472F60`, the session). |
| `0x221448` | — | read | Empty: overlay 32's `+0x6C`. |
| `0x221450`, `0x2214B0`, `0x221518` | — | read | Overlay 40 (`0x472E88`, setup `0x210988`). |
| `0x221540`, `0x2215A0`, `0x221610` | — | read | `0x472DB0`: a pause menu class `ov_open` never builds (`+0xC4` cleared). |
| `0x221638`, `0x2216A0`, `0x221710` | — | read | Pause menu 1 (`0x472CD8`). |
| `0x221738`, `0x2217A0`, `0x221810` | — | read | Pause menu 2 (`0x472C00`). |
| `0x221838`, `0x2218A0`, `0x221910` | — | read | Pause menu 3 (`0x472B28`). |
| `0x221938`, `0x2219A0`, `0x221A10` | — | read | Pause menu 4 (`0x472A50`). |
| `0x221A38`, `0x221AA0`, `0x221B10` | — | read | Pause menu 5 (`0x472978`). |
| `0x221B38`, `0x221BA0`, `0x221C10` | — | read | Pause menu 6 (`0x4728A0`). |
| `0x221C60`, `0x221C38` | — | read | Overlay 7 (`0x4727C8`, the options). |
| `0x221CC8`, `0x221D28`, `0x221DA0` | — | read | Overlay 39 (`0x4726F0`, the online error; `+0x9C`, `+0xA0`). |
| `0x221DC8` | — | read | Empty: overlay 39's `+0x6C`. |
| `0x221DF8`, `0x221DD0` | — | read | The autosave (id 36, `0x472568`): copy on the memory card base, destructor (`0x1D5470`). |
| `0x221E60`, `0x221E38` | — | read | Overlay 8 (`0x472490`, before a race). |
| `0x221EF0`, `0x221EC8` | — | read | Overlay 9 (`0x4723B8`, before a trick event). |
| `0x221F80`, `0x221F58` | — | read | Overlay 21 (`0x4722E0`). |
| `0x222010`, `0x221FE8` | — | read | Overlay 20 (`0x472208`, before a rival challenge). |
| `0x2220A0`, `0x222078` | — | read | The replay save (`ov_savereplay_new`, `0x472080`; memory card base). |
| `0x222108`, `0x2220E0` | — | read | The records save (`ov_saverecords_new`, `0x471EF8`). |
| `0x222148`, `0x2221A8`, `0x222210` | — | read | `0x471E20` (setup `0x200260`): built by no one. |
| `0x222260`, `0x222238` | — | read | Overlay 16 (`0x471D48`, the rewards' list). |
| `0x222300`, `0x2222C8` | — | read | The memory card overlay `0x471BC0`. |
| `0x2222F0`, `0x2222F8` | — | read | Empty: `0x471BC0`'s `+0x9C` and `+0x12C`. |
| `0x222340`, `0x2223A0`, `0x222408` | — | read | `0x471AE8` (setup `0x20E980`): built by no one. |

## The rest of the file

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x222430` | `font_printf_centred` | read | `(font, x, y, format, …)`: the variable arguments spilled and passed as a list to `0x392548`, which formats a string (`0x318EE8`), draws it centred (`font_draw_centred` `0x392458`) and frees it. No references (a debug helper; the front end has its own copy at `0x1DCA88`). |
| `0x222470` | — | read | A static constructor (`.ctors` word `0x43CA5C`): `0x212830(1, 0xFFFF)`, the UI file's static initialisation. The bytes after it (`0x222490`–`0x2224E4`, not a Ghidra function, no reference) are a CRC-16 of (buffer, length) started at 0xFBEA with the table `0x441938`: an unused copy of `crc16_arc` (`0x3E5EB8`). |

## Values, tables and the call

A table's slot (32 bytes): `+0x00` the key (8 bytes of value, `+0x08` its type), `+0x0C` the value (type at `+0x14`), `+0x18` the next entry of the chain, `+0x1C` the vtable `0x4794D0`. The slot array holds n = mask + 1 heads (the handle's `+0x0C` is the mask, 31 for `newtable`); further entries are allocated (0x20 bytes, tag `0x4794C0`) and chained behind a head. A slot is empty when its value's type is 0.

**The bucket** is the key's 4-byte payload, unsigned, modulo the mask (`divu`): a key goes in slot `payload % 31`, so slot 31 is never used, and an integer 1 and a float 1.0 (bits 0x3F800000) land in different buckets. **Key equality** within the chain: the same type compares the payload's bits; an entry of float type matches an integer key when the float equals the integer converted; an entry of integer type matches a float key when the integer equals the float truncated (`cvt.w.s`); an entry of kind type (3) matches an integer key by bits; nothing else matches (an integer entry never matches a kind key). Since a float and an integer of the same value rarely share a bucket, the mixed matches act only by chance.

**Get** (`luno_table_get`): an empty head means nil at once, even when entries are chained behind it. **Set** (`luno_table_set`, nil key: nothing): an empty head takes the key and value (a nil value leaves it empty); a matching head has its value replaced, nil included, which empties the head and so hides its chain from every later get (a later set of another key in that bucket then fills the head, the hidden entries staying behind it); a matching chained entry has its value replaced, and set to nil it is unlinked and destroyed, **but its link is not cleared first, so its destructor (`luno_entry_destroy`) destroys every entry after it too**, leaving the previous entry pointing at freed memory (read in the disassembly, `0x2256C0`–`0x2256E4`); no match appends a new entry at the chain's end unless the value is nil.

**The call op** (`0x1B`, `luno_run` at `0x223F28`): with R[B] nil, `0x2224E8`; else `luno_call_value(frame, R[B], R[0], R[C], R[A])`: the new register file has function 0's register count (whichever function is called; ported, `ssx3-script`'s `vm.rs`), all nil; **the callee's R[0] is the caller's R[0]**, taken as a table reference (type 4) whatever it holds; R[1] the argument R[C] (a table referenced, a function's 8 bytes, else the 4-byte payload, with its type); then `luno_run` with the function value and R[A] as where the result goes.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x222690` | `luno_call_value` | read | The call op's frame (above). |
| `0x224C48`, `0x224CC0` | `luno_func_save`, `luno_func_load` | read | A function value to a stream and back: its script pointer less a base (the third argument), then its index; the load adds the base. The stream is a GCC 2 object: write `+0x0C`, read `+0x14` of its vtable. |
| `0x224D48` | `luno_table_free` | read | A table handle's deleting destructor: each slot's entry destroyed from the last (its vtable `+0x0C`, flag 0), the slot array freed, the handle freed with bit 0. |
| `0x224DE8` | `luno_tableref_new` | read | `(ref, n)`: the reference cleared, then `luno_table_alloc(ref, n)` (`newtable` passes 32; `luno_value_load` 0x20). The 0x28 bytes after it (`0x224E10`, inside the same Ghidra function) are the copy constructor: the other's table, its count + 1. |
| `0x224E38` | `luno_tableref_release` | read | The count `+0x08` − 1; at 0 `luno_table_destroy`; frees the reference with bit 0. |
| `0x224F78` | `luno_table_destroy` | read | `luno_table_free(handle, 3)` when there is one; the reference cleared. |
| `0x224FB0` | `luno_table_clear` | read | Every entry destroyed and the slot array replaced by a new empty one of the same size (mask + 1 slots, tag `0x4794B0`). |
| `0x225128` | `luno_table_get_kind` | read | `(ref, key)`: the get above with a kind key (type 3) built from an integer; the value's address or the static nil (`0x4C8A98`). No callers. |
| `0x225290` | `luno_table_get` | read | `gettable` (above). |
| `0x225380` | `luno_table_set` | read | `settable` (above). |
| `0x225828` | `luno_table_save` | read | `(ref, stream, base)`: the handle's first 8 bytes, the count of non-empty entries over all slots and chains, then each entry's key and value (`luno_value_save`), slot by slot, head first. |
| `0x2259F0` | `luno_table_load` | read | The reverse: the entries and slot array thrown away, the handle's first 8 bytes read back (its count and mask kept), a new empty slot array, then the count and each pair read (`luno_value_load`) and set (`luno_table_set`). |
| `0x225CE8` | `luno_value_load` | read | A value from a stream: its type; a function (`luno_func_load`), a table (a new reference of 32 slots, `luno_table_load`, assigned) or the 4-byte payload. |
| `0x2267B0` | `luno_entry_destroy` | read | `cLunoTableEntry`'s destructor: the next entry destroyed (flag 3, so the whole chain behind it), the value and the key released, freed with bit 0. |

## The SSX game manager (`0x227FC8`–`0x228F28`)

The manager's vtable is `0x47D418` ([main.md](main.md)): `+0x14` is `ssx_game_exit`, `+0x24` `ssx_game_shutdown`. `ssx_game_load_resident` runs from InitLoadScreen's load (`initload_load` `0x2324A0`, [gameflow-2.md](gameflow-2.md)).

**What the game keeps loaded** (`ssx_game_load_resident`, in order): the IOP modules (`iop_load_modules`); `data/audio/music.big` (`+0xD8`), `music2.big` (`+0xDC`), `audio.big` (`+0xD4`), `speech.big` (`+0xE0`), each only when the file exists (`file_exists`), opened with priority 100 (`0x3DE8A0`); `0x255C60` (online); `data/scripts/scdat.big` (`+0xE4`), `data/char/mdlps2.big` (`+0xE8`), the eleven riders' texture archives `mobytxp`, `kaoritxp`, `allegtxp`, `mactxp`, `zoetxp`, `grifftxp`, `elisetxp`, `natetxp`, `psymotxp`, `viggotxp`, `othertxp` (`+0xEC`–`+0x114`, the names at `0x441D00`), `rwrdps2.big` (`+0x118`); the `ScriptEngine` (0xA50 bytes, gp−0x84C; [nis.md](nis.md)); the input maps `data/config/input.map` (`+0xB8`) and `input2.map` (`+0xBC`); one `Input` object a pad (`+0xB0`, `+0xB4`), each given its pad (`+0xA8`, `+0xAC`) and **the first map for both** (`+0xB8`); the fonts (`cUIFontInterface`, `+0x88`: `fefont` `data/fonts/fefont.sfn`, `hudfont` `hudfont.sfn`, by name hash); the back end (`+0x78`); the screen and the locale (`game_screen_apply`, `game_locale_apply`); `0x311598`; `GameAnimMap` (0x1848 bytes, `+0x94`) and `AnimDataBase` (0x3FC, `+0x90`); the audio system made with the options' sound mode (the options word at `0x535010`, bits 12–13) and `0x31A1B8`; the music, effects and speech volumes (bits 0–3, 8–11, 4–7), the DJ (bit 17) and arcade (bit 16) switches; the world trigger manager; with `-track` (`+0xCC` not empty) the back end's interface 0 and the track's name copied to `0x4A46B8`.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x227FC8` | `game_mcman` | read | `mcman_get` (86 callers). |
| `0x227FE8` | `game_mcman_exists` | read | Whether the MCManager exists (gp−0x49C, `0x23C728`). No callers. |
| `0x228008` | `ssx_game_shutdown` | read | The manager's `+0x24`: the two input maps freed, the fonts (`+0x88`) freed, the pad cache (gp−0x850, `0x326530`) destroyed, the script engine shut down and deleted, the graphics manager (gp−0x854: its `+0x10D8` vtable `+0x1C`) shut down and deleted, every archive opened above closed (`0x3DE910`, 100), world triggers and the sound object destroyed, the back end deleted, the GameModeMan deleted (`gamemode_man_delete`), the front end's async loader (`+0x11C`) and `+0x9C` deleted, gp−0x848 cleared. |
| `0x228318` | `ssx_game_load_resident` | read | Above. |
| `0x228AC0` | `game_locale_apply` | read | The front end's locale (`+0x8C`, `FELocale` 0xC0 bytes, made once), given the language from the options word's bits 22–24 (its `+0x04` object's vtable `+0x1C`), then `0x195BA8` loads its file ([ui.md](ui.md)). |
| `0x228C00` | `ssx_game_exit` | read | The manager's vtable `+0x14`: world triggers and sound object destroyed, the platform (`game_platform_destroy`), the display object's (gp+0x2B10) vtable `+0x3BC`. |
| `0x228C50` | `game_screen_apply` | read | The display object's screen mode (`+0x144`) from the options word's bits 20–21 (0, 1, 2; 3 gives 0), then its screen position (`+0x64`) from the options' signed bytes `+0x06` and `+0x05`. |
| `0x228F28` | `iop_load_modules` | read | `USBD.IRX` (`hub=1`), `USBKB.IRX` (`keybd=2`), `DEV9.IRX`, `INET.IRX` (`mem=96KB`), `NETCNF.IRX` (the icon paths, `icon=%sCNF\SYS_NET.ICO…` on `cdrom0:\`), `INETCTL.IRX` (`-no_auto`), `SMAP.IRX`: loaded, it sets gp−0x704 (the network adapter); `PPP.IRX`, and `PPPOE.IRX` with the adapter; a wait (`0x3E4E98(10)`); with the adapter `LIBNET.IRX`, `DRTYSCKF.IRX`, `LGAUD.IRX` (`rpc=0`), `VOIPF.IRX`, whose result picks `0x3F6628` or `0x3F6698` (voice on or off); then `0x2664B0` (online's start-up). |

## The 2D crowd's list (`0x229268`–`0x229F70`)

The manager at gp−0x6F0 ([scripts.md](scripts.md), *Crowds*): `+0x00` the flipbook animator, `+0x04` a buffer, `+0x08` 128 slots, each an instance id (index << 8 | location) or −1.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x229268` | `crowd_destroy` | read | All slots cleared, `+0x04` freed and gp−0x6F0 cleared, the animator deleted (`0x2DB428`, 3), freed with bit 0 (from `gamemodule_leave`). |
| `0x229388` | `crowd_clear_all` | read | Each used slot cleared. |
| `0x2293F8` | `crowd_drop_location` | read | `(manager, location)`: each slot whose id's low byte is that location cleared (from `race_location_unloaded`). |
| `0x229488` | `crowd_restart` | read | `crowd_clear_all`, `crowd_reset` (from `race_reset`): the regions emptied, 128 timers drawn from `rand_clock`, the flashes cleared; the flipbook's animator (`+0x04`, `texanim_step` in `crowd_tick`) left running (re-read 2026-10-21; ported, `Crowds::reset` before the scripts start). |
| `0x229B80` | `crowd_clear_slot` | read | Slot i = −1. |
| `0x229E10` | `crowd_save` | read | The 128 slots (0x200 bytes) to a stream (from `snapshot_save` `0x26D540`). |
| `0x229E48` | `crowd_load` | read | Cleared and reset, then 128 words read and each used one made again (`crowd_region(manager, slot, id)`); from the snapshot's restore (`0x26D918`). |
| `0x229F70` | — | read | Empty; called by `world_draw_view_cull`. |

## Corrections to other files

- [gameflow.md](gameflow.md), row `0x220D80`–`0x222470`: only the overlays' destructors put back `0x474A48`; the front-end states' put back `0x46CD10`; `0x222430` and `0x222470` aren't constructors (above).
- gameflow.md: `0x224DE8` takes the slot count from its caller (and holds the copy constructor); `0x224FB0` clears a table, it doesn't load one; `0x225128` is a lookup by kind key, not a release of two values; `0x228C50` applies the screen mode and position (the language is `0x228AC0`'s; [ui.md](ui.md) has it right); `0x229E10` is the crowd's save, not draw-list code; `0x228C00` is the game manager's `+0x14` (as is [render.md](render.md)'s "thread and semaphore calls", wrong).
- [events.md](events.md): `41freestyle_pre`'s vtable is `0x4723B8` (`ov_open`'s id 9; its `+0x24` is `ov_pretrick_setup`), not `0x4723A8`.
- [scripts.md](scripts.md) (*The virtual machine*): in the call op the callee's register 0 is the caller's register 0 (shared as a table) and register 1 the argument; the result goes to R[A].

## For the port

- **Tables** (`ssx3-script`'s `vm.rs`, `Table`): ported (2026-10-12) as the game has them: n slots (`newtable` 32, a location's 64, a process's 8), the bucket the payload % (n − 1), the matches inside one bucket, the emptied head hiding its chain, and a chained entry's delete taking every entry after it. No retail script (all of `bam.ssb`'s locations, scanned) sets a table entry from a nil constant or uses a float key, so none is known to see the difference; a table or a function as a key goes in slot 0 (the game buckets it by its pointer).
- The call (register count from function 0, register 0 shared, register 1 the argument) is as the port has it (`vm.rs`'s `run`).
