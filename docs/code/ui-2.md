# The UI, second pass: overlays' tails, the engine's leftovers and the slides area

The functions the coverage map still listed as skimmed in three areas (round of 2026-10-12): **ui-screens2** (`0x200000`–`0x220000`, 101), **ui** (`0x397000`–`0x3A4000`, 51) and **slides** (`0x2D00F8`–`0x2DC4D8`, 95). Each was decompiled or disassembled, its constants and gp words resolved, its vtable slot or callers found (`code-refs`, the ELF's words), and the caller's set-up read where it matters. [ui.md](ui.md) stays the reference for the engine, the HUD and the overlays; this doc adds what each remaining function does. The slides area holds almost nothing of the slides (those are read in [scripts.md](scripts.md)): it is debug-menu items, the comm byte cursors, the memory card device's small methods, two machine classes' destructors, the crowd's flipbook and the glow manager.

Conventions as in ui.md: an element's vtable `+0x4C` shows or hides it (flag bit 6), `+0x44` passes over it (bit 5), `+0x34` enables it (bit 3), `+0x3C` activates it, `+0xCC` greys it; a state's `+0x9C` gets element events (1 focus, 2 focus lost, 5 chosen, 6 back), `+0xA4` answers which feedback an event gets (0x100 the element's thread, 1 the sound, 0x101 both, 0 none); `0x780` in the state word is phase 7 with bit 7 (destroyed when closed).

# Part 1: ui-screens2 (`0x200000`–`0x220000`)

## Two overlays nothing builds: the rewards list and the trophy

Vtables `0x471E20` and `0x471AE8` (luno-2.md: built by no one). `ov_rewardslist_setup` (`0x200260`): the screen `rewardslist` with its thread 0 as `+0x40`, the HUD hidden (`ov_enter_hide_hud`). `ov_trophy_setup` (`0x20E980`): `34trophy` with its thread 0; the HUD left alone. Both events (`0x2002D0`, `0x20E9E8`, the same code): no element, nothing; chosen (5): the element coloured (1, 1, 0, 0) ARGB (red) and, when its value (`+0x18`) is 1, the engine's word 0 (an object with its vtable at `+4`: the flow) asked `+0x24(state, 1)` for a state, which replaces the top (`uistack_push_replace`, a null when the value isn't 1); back (6): the flow's `+0x2C(state, value)`, a non-null answer replacing the top.

## The map overlay's wrappers (33)

Read already in [frontend.md](frontend.md) (*The map over a race*) and confirmed: `ov_map_start` (`0x2085A0`: `uistate_start`, then the map's start `0x200B08`), `ov_map_exit` (`0x2085D0`: `map_exit`, `ov_exit`), `ov_map_transition_in` (`0x208580`, its answer passed back), `ov_map_object_made` (`0x208560`, `0x200A18`), `ov_map_input` (`0x208680`, `0x2027B0`), `ov_map_after_input` (`0x2086A0`, `0x2027B8`), `ov_map_answers` (`0x208658`: 0x101 when `0x202780` answers non-zero, else 0). `ov_map_event` (`0x208600`) sets the state word to `0x780` (phase 7 **and bit 7**, destroyed when closed), which frontend.md gives as phase 7 alone. `map_event_open` (`0x200B98(map, the event record by value, peak)`, 0x6C bytes copied to the stack): event 0x17 → 0; type (`+0x08`) 4, a peak challenge of kind 6, 7, 8 by the peak (0, 1, 2), type 5 kinds 9, 10, 11, answered not locked (`career_peak_challenge_locked(Score interface, 0, the first player's character, kind)` false); any other type, whether `reward_medal(Reward interface, 0, character, type, event)` isn't −1.

## Chat in the standings and the private messages (40)

**`ov_standings_chat`** (`0x20A528`, from `ov_standings_setup` at `0x1E799C`, which keeps its answer): in a network game (`0x534530`) with a screen (`+0x40`) and the game comm (gp−0x21C) whose word 0 is set, `gamecomm_receive_text(comm, +0x58, 65)`; a message hides `helptext` and `helptexts` and adds to `textScrollChat` the line *name*`: `*message* (the name at `0x5349C8`, the reference-counted string class `0x318000`/`0x318638`, appended by `ui_scrolltext_append_ascii`), kept in view by `fe_scrolltext_keep(text, 40, 4, old count, old selection, old top, follow when it had no lines, 1)`, shown; returns 1, else 0. (`be_interface(…, 7)` is called and its answer dropped.)

**`282ReadPrivateMessage`** (overlay 40, vtable `0x472E88`: `+0x0C` `0x221518`, `+0x24` `ov_pm_setup`, `+0x3C` `ov_pm_transition_in`, `+0x64` `ov_pm_update`, `+0x8C` `0x210E18`, `+0x9C` `ov_pm_event`, the rest the overlay base's), the in-race copy of the front end's read-message screen ([fe-screens-2.md](fe-screens-2.md)):
- **Setup** (`0x210988`): the screen with its thread 0 as `+0x40`; with it, `TextFromX` shown and set raw to the other console's name (`0x5349C8`); `AgreementSlider` taken from input (flag bit 0) with `+0x7C` `ChatUpArrow`, `+0x80` `ChatDownArrow`, `+0x84` `slideroutline2`, `+0x88` = 2; `textScrollChat` `+0x74` bit 0, scrolled by the right stick (`ui_scrolltext_set_stick(…, 1)`), shown, flag bit 7, coloured (1, 0, 0, 0) (black), its `+0xA8`–`+0xB4` four floats from `0x4C8708` (1, 1, 1, 1, set by the module's static constructor), its bar `+0xB8` the slider; the HUD hidden.
- **Transition in** (`0x210BA0`, called with the state's entering-again bit): with it, a waiting message (`gamecomm_receive_text` into `+0x9C`, 65 bytes) is added as theirs, else the keyboard opens (`0x210F88(state, 0, "", "", 0, 0, 61)`); done at once.
- **Lines** (`ov_pm_add_line`, `0x210C20(state, text, mine)`): `textScrollChat` gets *name*`: `*text*, the name this console's (`0x5349B8`) when mine, else the other's (`0x5349C8`); `fe_scrolltext_keep(text, 30, 8, old count, old selection, old top, 0, 1)`.
- **Update** (`0x210D68`): `ov_update`; online, once either pause timer of the comm (`+0x68`, `+0x64`) has run out, every child over the top closed (`uistack_close_children`) and the state put at `0x780`; then, with a screen, a waiting message added as theirs (the receive is called even with no comm object).
- **Child news** (`0x210E18`, not a Ghidra function): a child closing (0x16) that is the keyboard (`+0xE0`) clears `+0xE0` (the store sits in a `beql` delay slot).
- **Events** (`0x210E38`), with a screen: back (6) with no keyboard: the top closed and the state at `0x780`; chosen (5) with no keyboard: the keyboard (61 characters) with key 0x4B on; 0xD (the keyboard's Enter): a waiting message added as theirs, then the keyboard's text (`+0x74`), when not empty, sent (`gamecomm_send_text`) and added as mine; anything else the base's `ov_event_default`.
- **The keyboard** (`ov_pm_keyboard_open`, `0x210FE8(state, purpose, flags, result, max)`): a `cKeyboardPopup` (0x444 bytes, `fe_keyboard_new(engine, state, flags, 0xF)`) at `+0xE0`, pushed as a child on the screen's owner's stack; its `+0x18` the result, its most characters, `+0x43C` 0, key 0x4B on (1, 2), the top row, `+0x440` 1; `+0xDC` the purpose. `0x210F88` adds the static text and the starting text (`fe_keyboard_set_static`, `fe_keyboard_set_text`).

`ov_event_default` (`0x20A6F0`, the base overlay's `+0x9C`, vtable `0x474A48`, also the replay menu's and overlay 14's): the GameModule's current game state (`+0x200`) told through its vtable (`+0xC`) slot `+0x4C`, which every game state leaves at the empty `0x243BC0`: it does nothing.

## The replay menu (17) and the Quit to Main dialog (24)

- `ov_replay_object_made` (`0x20DE78`, vtable `0x4746E8` `+0x94`): **the items' values**: `option_savereplay` 0 (and, watching a saved replay (the Replay's `+0x608`), disabled, passed over and hidden), `option_exitreplay` 1, `option_continue` 2.
- `0x20DF58` (`+0xA4`, not a Ghidra function): 0 while the popup is closed (`+0x9C`); open, 0 for codes 2–4, else 0x101.
- `ov_replay_menu_up` (`0x20CBA0`, no caller): whether `64replay` is on the stack (`uistack_find`).
- `ov_yesno_quit_update` (`0x20DC18`, vtable `0x474538` `+0x64`, dialog 24 alone): `ov_update`; online, once either pause timer (`+0x68`, `+0x64`) has run out, `TransitionOut` played alongside and the top closed. The other dialogs' update (`0x21C870`) is `ov_update` alone.

## The unused `ov_open` (`0x20BB00`)

No reference. The same ids, sizes and vtables as `ov_open` (17 `0x4746E8`; 18, 19 `ov_savereplay_new`, `ov_saverecords_new`; 34 `ov_msgcenter_new`; 36 `memcard_save_state_new(…, 0x24, 0x2A)`; 37 `ov_autosave_new(…, 0x25)`), but every overlay's parent (`+0x20`) is the first active state and it is pushed as a child (`uistack_push_child`), not on top.

## The profile save (36) and the autosave (37)

Ported 2026-10-20: the profile save as `ssx3_hud::memcard::ProfileSave` in `ssx3_hud::overlay`'s `Kind::SaveCard` (the replay's save screens' popup handling, with the keyboard over it on `Fullkeyboard`); the autosave isn't (nothing on the disc opens it).

Both are memory card states ([frontend-online.md](frontend-online.md), *The memory card base*; [fe-screens-4.md](fe-screens-4.md) has the replay saves built the same way).

**The profile save** (`memcard_save_state_new` `0x2110D0(mem, engine, pads, purpose)`; vtable `0x472568`: `+0x0C` `0x221DD0`, `+0x24` setup, `+0x2C` exit, `+0x9C` events, `+0xA4` answers, `+0xD4` rows, `+0x10C` finish, `+0x12C`–`+0x13C` button help). The purpose (`+0x278`) is 0x2A from `ov_open` and the options screen (`0x1FA340`), 0x18 from dialog 38 (Quit to Main's save).
- **Setup** (`0x2111E8`): `121Profilesave_pda` with its thread 0, the PDA resident (`0x20D158`), the rows numbered (`0x2120C8`: texts `1`–`6` raw "1"–"6", `player1`–`player6` valued 0–5), the HUD hidden.
- **Rows** (`0x211268`): a result (`+0x1C0`) set marks `+0x22C`; with the file list on (`+0x214` = 3) `0x2113C8`, else `0x2112B8`. `0x2112B8`: the card checked (`+0x154`) and the device ready (its `+0x1AC`): the list on (`+0x11C(3)`) and `0x2113C8`; else the six rows ungreyed and passed over. `0x2113C8`: as `ov_savereplay_rows` with six rows `player1`–`6`: no card ready gives `kT_MEMNoCardsPS2` (`0x1D8288`) and the rows off; the status text into `Memory card text` (`mc_error_text`, 800, wrapped), `+0x21C` the port, `+0x15C`; `1percentage` coloured from `0x4C60C8` (the greyed colour), its text the device's `+0x204`, hidden; each slot's text (device `+0x74(i)` into `+0x234`); a file or a corrupt slot: with a card in the port passed over and greyed when corrupt, without one greyed and passed over; an empty slot with the card formatted (`+0x1BC`): the first one offered, the later ones greyed and passed over; unformatted, as a file; `arrowleft`, `arrowright` shown when there is a port that way (`0x1D9828(…, 1 or 0)` not −1).
- **Button help**: `0x211898(on)` (with `+0x22C` the argument, else 1; when it changed from `+0x230`) `ps2x`, `x_save`, `delete text`, `ps2sq` shown when it is 0; `0x2119B8` `delete text`, `ps2sq`, kept in `+0x220`; `0x211A50` `x_save`, `ps2x`, kept in `+0x224`.
- **Events** (`0x211C10`): chosen, not busy (`+0x1A8`), list on: the row's value to `+0x1C4` and the manager's `+0xF8`; in result 1 the keyboard (made once at `+0x1A4`: `fe_keyboard_new(engine, state, 0, pads +0x15)`, cursor `0x37`, eight characters, key 0x4B on, `+0x58`, the shifted digits off, keys 0xE, 0x27, 0x28, 0x34, 0x1A, 0x19, 0x35, 0x40, 0x41, 0x42 off, at least one character (`0x1CD0F8`)), the static text `kT_KEYUserName`, `+0x54` 1, the slot's name (`newplayer_name(…, +0x1CC)`), pushed as a child, `+0x1A0` 1, `+0x19C` 0. Back, not busy and not finished: `+0x1E4` 1, in results 0–2 the manager's state machine (`+0x748`, `+0x0C`) to 0, result 6. Square (7), not busy and not finished, a card in the port: the row chosen; in result 1 with a file there: busy, result 4, `mc_set_tick_mode(0)`, the manager's state 0x18. 0xD (Enter): the text widened into the manager's save name (`+0x276`); empty: `kT_MEMPlayerName` printed with the slot + 1; either way the slot's name (`newplayer_set_slot_name`) and the interface committed; `mc_begin_search(manager, 1, slot)`, result 3, `+0x1DC` 1, busy.
- **Answers** (`0x211B80`): codes 6 and 8 the thread and sound with a card in the port, the thread alone without; 9 the thread; others both.
- **Finish** (`0x211AF0`, once, `+0x1AC`): purpose 0x18 `race_leave(…, 0)`; else the top and its children closed (`0x39F268`). **Exit** (`0x211B58`): the base's (`0x1D5900`), `+0x1A4` cleared.

**The autosave** (`ov_autosave_new` `0x212180(mem, engine, mode)`: the base with kind 0, `+0x22C` the mode, vtable `0x471BC0`, id `+0x0C` 0x25, `+0x208` 1, `+0x1C4`, `+0x230` 0). Its builders: `ov_open(37)` with mode 0x25, which no call site loads as a constant (a scan of every `jal ov_open` and the instructions before it), and `ov_yesno_event`'s Quit to Main with mode 1, **on a dead branch**: `s0` is set to 0 at `0x20D8B4`, so the test at `0x20D8E4` always takes dialog 38 instead.
- Setup (`0x2121E0`): `122Autosave` with its thread 0, the HUD hidden. Input (`0x212328`): takes nothing.
- **Update** (`0x212250`): in result 1, not busy: `mc_begin_search(manager, 1, 0)`, `+0x1F0` 1, result 3, busy, `+0x1DC` 1; in result 3 with the current port's record (manager + port × 0xE0) missing its card (`+0x344`), formatted flag (`+0x348`) or sound flag (`+0x350`): quit (`+0x1E4`), result 6, `+0x1DC` and busy cleared. Then `fe_memcard_update`.
- **Rows** (`0x212330`): in results 0 and 6 `autosave_text` hidden; else `0x2123A8`: when busy changed (kept in `+0x230`), the `exclam` icon: not busy, the manager idle or finished: its anim stopped and `autosave_text` hidden; else the `@pulsingicon` anim put on it (`0x39F818(…, 9, 0, 0)`) and `autosave_text` shown as `kT_MEMAutosaving`.
- **Finish** (`0x212510`): once, the top and its children closed. **Exit** (`0x212550`): the base's, then by the mode: 1 `race_leave(…, 0)`; 6 the title screen (`cFEStateTitle`, `fe_title_new`) replaces the top; 7 the lodge (`cFEStateLodge`, `fe_lodge_new`); 0 free ride where the player last was (NewRace kind 4, type 12, `0x535608` = `charsave_last_place(…, 0)`, gp−0x1F38 = 1, committed, `cPreGameLoadScreen` as the next mode); others (0x25) nothing.

## Leftovers in `0x2126C8`–`0x2127D0`

`0x2126C8`: a variadic stub that returns its first argument; inside its bytes, `0x212708` a lexicographic less-than of two signed-byte ranges and `0x212770` their three-way compare (−1, 0, 1); no references. `0x2127D0`: a circular list's nodes freed and its sentinel relinked; no references.

## The module's static constructor (`0x212830`)

40,536 bytes of straight-line stores, run as `0x212830(1, 0xFFFF)` from `.ctors` (`0x222470`). Read by running its stores (an emulator of its lui/addiu/sw/swc1/sdl/sdr, scratch only): its blocks are
- `0x4C6288`–`0x4C6604`: a block of four-float vectors from gp−0x54A8… and immediates, **the same constants in every unit that includes the header** (the slides unit's `0x4D47A0`, the UI unit's `0x507DD0`); the HUD's colours are copies out of it (`0x4C8048` = `0x4C6458` = (1, 0.328126, 1, 0.353906) ARGB);
- the PDA's message table (`0x4C6608`, 256 records of 0x18, each first set up by `msgrecord_init` `0x21CBB8` in a loop at `0x21C27C`; ui.md *The message center*);
- `0x4A48D0`–`0x4A495C`: a 14-entry table of byte and word pairs (0x104, 0x205, 0x90C, 0xA0D, 0xB0B, 0xD04, 0xF05, the hash of `kT_MSGCOMPLMTN`) and four floats 0.7, read by nothing `code-refs` finds;
- the HUD's texture hashes, the meter pieces (`0x4BE838` `Empty Coil Top`…), the button glyphs (`0x4C8380`), the radar's pieces (`0x4C8658`), the pause and map colours (`0x4C84E4`–`0x4C85B4`), and `0x4C8708` (1, 1, 1, 1) (ui.md and events.md for each).

Left open: the vector block's entries one by one and the `0x4A48D0` table's reader.

## Constructors and destructors (`0x21C688`–`0x21D1A8`)

The overlays' destructors (each their vtable's `+0x0C`) and out-of-line copies of their constructors, which nothing calls (as fe-screens-4.md found for the front end). A constructor copy: `uistate_new`, `+0x98` the id, the base vtable `0x474A48`, `+0x48`, `+0x4C`, `+0x54` 0, `+0x58` the halfword at `0x4A1A08`, then the class's vtable. A destructor: the base vtable put back and `uistate_destroy(state, flags)`.
- `0x21C688`, `0x21C6C0`: the base's constructor copies (with engine 0; with engine and id). `0x21C720`: the base's destructor. `0x21C748`: `ov_may_pause` (`+0xCC`, eight vtables): `+0x4C`.
- One-option class (`0x474970`, setup `ov_one_option`): destructor `0x21C750`, constructor copy `0x21C778`. Yes/no class (`0x474898`, setup `ov_yesno_setup`): `0x21C7E0`, `0x21C808`; their update `0x21C870`.
- Destructors: 14 `0x21C890`; 17 `0x21C8B8` (constructor copy `0x21C8E0`); 23 `0x21C948`; 24 `0x21C970` (copy `0x21C998`, `+0x9C` 1); 25–28 `0x21CA08`, `0x21CA30`, `0x21CA58`, `0x21CA80`; 38 `0x21CAA8`; the PDA `0x21CAD0` (no vtable reset; copy `0x21CAF0`); the message center `0x21CB28`; the message view (`cOVState_ViewPopup`, `0x473E88`) copy `0x21CB50`, destructor `0x21CB88`, its transition out `0x21CBB0` (done at once); 10 `0x21CD28`/`0x21CD50`; 11 `0x21CDB8`/`0x21CDE0`; 22 `0x21CE48`/`0x21CE70`; 12 `0x21CED8`/`0x21CF00` and 13 `0x21CF80`/`0x21CFA8` (both with `+0xA0` 1 and the id hash of `finishov`); 35 `0x21D028`/`0x21D050`; the high-score list (`0x4737B8`) `0x21D0B8` (built with id 0; nothing calls it), `0x21D118` (with an id), destructor `0x21D180`.
- The HUD: constructor copy `0x21CBE8` (`uistate_new(…, 0)`, vtable `0x473DA0`, both views' bar widgets (`0x20EAE8` at `+0x50`, `+0xDC`), `+0x474` −1, `+0x478`, `+0x47C`, `+0x488`, `+0x48C` 1.0, `+0x480`, `+0x484` 0); `hud_destroy` (`0x21CC88`): the widgets destroyed last view first (`hudbar_widget_destroy` with 2), then `uistate_destroy`. `hudbar_widget_destroy` (`0x20EB50`, its vtable `0x473E70` at `+0x38`): the widget count gp−0x984 down by one, at 0 the pieces-found flag gp−0x988 cleared; freed on bit 0.
- `0x21CBB8` `msgrecord_init`: a 0x18-byte record, word 0 = 1, the rest 0; its bytes `0x21CBD8` and `0x21CBE0` set and get gp−0x994 (the HUD's progress-bar flag copy, ui.md). `0x21CD10`: an icon constructor's helper, the low nibble of the byte at its argument cleared (six callers). `0x21D1A8`: `font_printf(a, b, va_list)` over its own variadic arguments; no caller.

## The collectibles count (HUD element 0x80)

**`hud_draw_collectibles`** (`0x21F9F8(p, hud, layouts, rider, view)`, from `hud_draw` at `0x1F0444` when the view's flag 0x80 is set; p is trick message 0x31's progress when that message's handler ran this frame (`0x1EF678` sets `$f29`), else 1). Nothing unless the current event's sections are loaded and the load was a blocking one (`section_event_loaded`, the section manager GameModule `+0x78`, its `+0x1BC` event). **The pop**: while p < 0.43995428 (gp−0x533C), with x = p × 2.2729635 (gp−0x5338), the scale 1 + sin_table[(int)(x × 12.566371 × 81.48733) & 0x1FF] × 0.19996199 × (1 − x²) (gp−0x5334, −0x5330, −0x532C), else 1. Layout record 57 (`layouts + 0x804`): its place; its size from texture record 5 (`collectibles_icon`, `hud+0x4A8`); its scale; size and scale × the pop; placed (`hud_place`, scale (1, 1), the record's alignment `+0x20`, `+0x21`, the view); the graphics manager's layer (gp−0x854 → `+0xE84` → `+8` bits 5–9) the record's `+0x22`; the icon drawn white. The text at the icon's right edge, centred on its height by `hudfont`'s line height (`+0x14` × its size `+0x34` × the scale's y): its colour the record's once the pop is over (p > 0.44), **(1, 0.328126, 1, 0.353906) ARGB, green, while it pops** (`0x4C8048`); `hudfont`'s draw scale its size × the record's scale; the text "%d/%d" of the collectibles found (`mission_event_found(Mission interface, the rider's index (rider interface `+0x3C`), event)`) and their total (`event_collectible_total`); the font's scale put back.

# Part 2: ui (`0x397000`–`0x3A4000`)

## The engine, states and the stack

- `ui_accept_visitor` (`0x3972D8`) and `0x397308` (the same code): every element's vtable `+0x14` and `+0x1C` (157 vtables): `(element, visitor)` → the visitor's vtable (at its `+0`) slot `+0x14` with the element. The pair overrides both (below).
- `ui_engine_destroy` (`0x3976C0(engine, flags)`, from the GameModule's leave and the front end's): word 0 (the flow, its vtable at `+4`) destroyed (3), the `.LUI` file (`+0x04`) freed, the input object (`+0x0C`) and the sound object (`+0x14`, its vtable at `+0`) destroyed (3), the texture table (`ui_textures_free` `0x397BC8`: each texture of `+0x04` (count `+0x08`) released through the graphics manager's `+0x194`, the arrays `+0x04` and `+0x0C` freed) and the stack (`0x39E528`) torn down, freed on bit 0.
- `uisound_base_new` (`0x39DDD8`): vtable `0x46D9A0` at word 0; the base of `OVUISound` (`0x1A2F70`) and of the static object at `0x4A5458` (`0x3A3A98`).
- `uistate_destroy` (`0x39DEE0(state, flags)`): the base vtable back, the screens (`+0x24`) destroyed, the embedded list's node vtables put back and the nodes unlinked, freed on bit 0. `uistate_exit` (`0x39DFF0`, `+0x2C`): every screen destroyed. `uistate_start` (`0x39E010`, `+0x34`): the first screen's root given to the state's `+0x6C`. `uistate_end` (`0x39E058`, `+0x5C`): empty.
- **`0x39E1D8` is the state's `+0x6C`, which activates an element** (its `+0x3C` with 1); ui.md's row calls it "a child's news: its transition in again" (below).
- `uistack_setup_again` (`0x39E5E0(stack, phase)`): the first state in that phase that isn't resident: phase 2, drawn, entering again, active (bits 3–5); true if one was found. `uistack_any_in_phase` (`0x39E6B0`): whether a non-resident state is in that phase. `uistack_set_drawn_chain` (`0x39F308(stack, state, drawn, last too)`): bit 3 set to `drawn` on each state from the given one down its children (while `+0x20` is set) that is before phase 6, and on the last one too when asked (from `uistack_step`).

## Screens and threads

- A thread's `+0x12` is a byte (the step); **`+0x13` bit 0 marks it running and bit 1 the main thread** (not alongside), as `ui_screen_play_thread` writes them. `ui_screen_main_thread` (`0x39C310`): the first thread with bit 1, else 0. `ui_thread_stop` (`0x39C068`): unlinked and destroyed (3).

## Elements

- `ui_icon_set_texture` (`0x399280(icon, hash)`): `+0x7C` the texture record found in the owner's engine's table (four callers, overlays and the front end).
- **The list box's choices** (each 20 bytes from `+0x98`: `+0x04` wide, `+0x08` ASCII, `+0x0C` value, `+0x10` a signed byte): `ui_listbox_set_wide` (`0x3998D0(box, i, wide)`, from the refresh): only with a strings object, the old wide string freed and a copy kept (`UILISTBOXSTR`). `ui_listbox_add_wide` (`0x39A000(box, wide, value)`): a copy appended, its ASCII 0, the value; returns its index; the 32-choice bound isn't checked. `ui_listbox_selected_ascii` (`0x39A258`): the selected choice's ASCII string, 0 past the count. `ui_listbox_set_ascii` (`0x39A340(box, i, ascii, value)`, `UIListBoxEntry`): the old wide buffer freed and a new one made only when length + 1 is below the choice's `+0x10` byte (nothing here writes it), else reused whatever its size; the string widened into it; ASCII and value kept. `ui_listbox_set_count` (`0x39A428(box, n)`): the count, the first selected, `+0x74` bit 4, the owner told 9.
- `ui_menu_last_from` (`0x39B3C8(menu, i)`, no caller): from i (held below the count) down, the first item it may stop on (with `+0x90` bit 2 the owner's `+0xA4(menu, 1, i)`, else not passed over); none 0xFF.
- **The pair** (`0x4941D8`): `ui_pair_accept` (`0x39B888`, `+0x14`), `ui_pair_find` (`0x39B8B8`, `+0x1C`: the pair when the visitor takes it, else the first of its children `+0x78`, `+0x7C` that answers), `ui_pair_free_children` (`0x39B9C0`: both destroyed, cleared; from `0x3A5028`), `ui_pair_tick` (`0x39BD18`, `+0x9C`: its own tick, then both children's).
- Destructors (`+0x0C`, the element base `0x39F798` last): the progress bar (`0x39BD90`: the back and the bar), the scroll (`0x39D410`: `+0x74`, `+0x78`), the slider (`0x39DA78`: `+0x88`, `+0x8C`), the vector (`0x3A2E40`: its arrays `+0x7C`–`+0x8C`).
- **The scroll bar** (`0x493E38`): load `0x39D498` (the element's); draw `0x39D4B8` (with both children, each shown one at its place plus the offset). **`ui_scrollbar_set`** (`0x39D570(bar, top, shown, total)`; from the menu `0x39B224`, the scrolling text `0x3A13E0` and `0x1B3DD8`): with an up label (`+0x8C`) and top below the old one, that thread played alongside on its screen, with a down label (`+0xA5`) and top above it, that one; `+0xC0` top, `+0xC8` shown, `+0xC4` total kept; nothing more without the track (`+0x74`) and thumb (`+0x78`). Every part shown (`ui_scrollbar_show` `0x39D9B8`: the arrows `+0x7C`, `+0x80`, the outline `+0x84`, thumb, track, shown or hidden). With a total: running down (flag bit 0) the thumb's height is the track's × shown ÷ total (at most the track's) at the track's top + its height × top ÷ total (across, the thumb keeps its box and place); up arrow shown when top isn't 0, down arrow when top + shown < total. A thumb shorter than the track: outline, thumb and track shown. Else by `+0x88`: 0 all hidden; 1 the arrows and the thumb hidden; 2 the arrows shown, the thumb hidden; other values leave them. The thumb then placed and sized (`+0xAC`).
- **The text**: `ui_text_size` (`0x3A0B80`, refreshed first when needed): the font's measure of the string (`font_measure16` at the element's scale), the default `0x4FEAD8` without a string or font; only the first line counts (the lines are split with zeros). `ui_text_line_count` (`0x3A0C40`, no caller): `+0xA8` after a refresh.
- **The scrolling text**: `ui_scrolltext_font` (`0x3A0E20`); `ui_scrolltext_set_stick` (`0x3A0E60(text, stick)`: `+0x88`–`+0x8B` the input ids for up, down, left, right: 0–3, or 4–7 with the stick). `ui_scrolltext_grow` (`0x3A14A8`: the line array `+0xBC` one longer, `UITEXTSCBUF`, the count `+0xC8` up; the new slot cleared only when there was an array). `ui_scrolltext_add_line` (`0x3A1748`: a copy, `UITXTSCRSTR`). **`ui_scrolltext_append_ascii`** (`0x3A1548(text, ascii)`, the chats' and the front end's): marked in place, nothing without a font; the string widened (`UITEXTTEMP`) and split: a doubled backslash ends a line (both dropped), a CR ends a line, else each glyph's advance × the x scale summed and a space remembered; past the width (`+0x60`, strictly) the break goes at the last space, or **with none at the character before, which is dropped**, when that index is above 0 (the sum cleared, the scan resumed after the break); the rest added when not empty. Unlike `ui_scrolltext_split` (`0x3A1880`) it appends, and it takes a CR. `ui_scrolltext_set_ascii` (`0x3A17D0`, no caller): cleared, key 0, in place, `+0xC4(0)` (`+0x74` bit 4), then appended. `ui_scrolltext_remove_line` (`0x3A1AE0(text, i)`, from `fe_scrolltext_keep`): the array one shorter without line i, **whose string isn't freed**. `ui_scrolltext_line` (`0x3A1BB8`): line i, 0 out of range.
- **The vector**: `ui_vector_set_colour` (`0x3A2EE8`, `+0x5C`, not a Ghidra function): the colour to `+0x1C` and, with vertex colours (`+0x7C`), every vertex (`+0x74` >> 17 of them) given it × 255 truncated. `ui_vector_tick` (`0x3A3878`, `+0x9C`): its anim applied at the frame and advanced.
- **Texture helpers nothing calls** (each `(texture record, box, colour, flags)`; the texture's id to the render state's `+0x10`; flag 1 swaps u, flag 2 swaps v; vertices' alpha × 128, colour × 128 or × 255): `ui_draw_texture_box` (`0x3A1BF0`), `ui_draw_texture_fill` (`0x3A1D70`: filled from the bottom by p), `ui_draw_texture_tiled` (`0x3A1F08`: cols × rows tiles, the last cut, `0x38E138` or with flag 4 `0x38E288`), `ui_draw_texture_xform` and `ui_draw_texture_tiled_xform` (`0x3A2550`, `0x3A2718`: the same with a nine-float transform through `0x38DE38`/`0x38DFB8`, `0x38E3D0`/`0x38E5B0`). `0x3A3A58`: returns its argument.
- **The UI unit's statics** (`0x3A3A98(init, 0xFFFF)`, from `.ctors`/`.dtors` `0x3A61A4`, `0x3A61C4`): the header's vector block at `0x507DD0`–`0x50814C`; the object at `0x4A5458` (`uisound_base_new`), the text shadow's offset (2, 2) at `0x4A5460`; on destruction the object's vtable put back.

# Part 3: the slides area (`0x2D00F8`–`0x2DC4D8`)

## Debug menu items

The tools area's widgets ([network.md](network.md), *MenuSys*): an item's vtable `+0x0C` destroy, `+0x14` input, `+0x24` measure, `+0x2C` draw. The three new kinds here are built by nothing.
- **A three-float line** (`dbgitem_vec3_new` `0x2D0118(item, name, pointer)`, vtable `0x486228`; `+0x14` the pointer, `+0x18` the name): `+0x1C` 0 (`0x2D0170`); measure (`0x2D0178`) and draw (`0x2D0228`) "%.2f, %.2f, %.2f" of the three floats beside the name (`0x2CA1F0`, `0x2CA6B0`).
- **A vector** (`dbgitem_vector_new` `0x2D02D0(min, max (float registers), item, a1, pointer, name)`, vtable `0x4861C8`, no caller): a submenu (`0x2CF588`) of three float items `X`, `Y`, `Z` (ids 0–2, the pointer's three floats, the range) and the line above; `+0x670` 0. Its input (`0x2D0410`): the submenu's (`0x2CF730`), then, with `+0x670`, each float item's value (`+0x24` × the float + `+0x28`) taken as a vector, normalised when not zero, and written back.
- **A curve** (`dbgitem_curve_new` `0x2D0530`, vtable `0x486178`, name "Hello there!", no caller): `+0x18` the point count, `+0x28` the points (x, y floats), `+0x2C`/`+0x30` and `+0x34`/`+0x38` the ranges' minima and maxima, `+0x1C` and `+0x20` masks of points whose x or y is fixed, `+0x3C` a direction (−1, 0, 1: y falling, free, rising), `+0x24` the selected point, `+0x40` editing. Input (`0x2D0630`): disabled (flag bit 3) nothing; command 6 toggles editing; not editing, the base input; editing, 8 or 7 leave, 4 and 5 select the point before or after; the menu system's analogue pairs (`0x2CA170` − `0x2CA190` for y, `0x2CA150` − `0x2CA130` for x) move the point by the difference × the range × 0.008333334 (`0x49EAC8`, `0x49EACC`), held to the range, y kept monotonic with its neighbours by `+0x3C`, x kept at least (x range) ÷ max(50, 2 × count) from its neighbours; a change tells the owner (`+0x12C`'s `+0x24`). `+0x34` (`0x2D0608`): the base's (empty), editing off. Measure (`0x2D0A70`): wide enough for the name or "9.999,9.999" + 164; high 80 (or twice a line + 6) + 24 while edited, else a line + 12. Draw (`0x2D0C20`): the owner's background, the name in the font at scale 2 in `0x4D4DA0` (focused) or `0x4D4DB0`, the selected point "x,y" while edited, a 100-wide graph at the right: its box in `0x4D4DC0`, a layer up the zero line in `0x4D4D80` (when the y range crosses 0), two up the segments in `0x4D4DD0`, three up the selected point's 5 × 5 box in `0x4D4DE0` (colours from the slides unit's statics).
- **A message window** (`dbgwindow_new` `0x2D1468`, `0x2D1518(menu, title, text)`; `+0x12C` vtable `0x486120`, no caller): a label, a gap (10 or 30) and a text item.
- `dbgitem_colour_input` (`0x2D00F8`, the colour item's `+0x14`): the submenu's input.
- **The small methods** (`0x2D3720`–`0x2D3D58`): `0x2D3720` empty (`+0x44` of eight vtables); destructors (the item base `0x2C9FA8(item, flags)`) of `0x4867F0` (`0x2D3790`), the choice (`0x2D37C0`), the link (`0x2D3808`), the text (`0x2D3838`), the action (`0x2D3860`), the callback (`0x2D38A8`), the label (`0x2D38D8`), the gap (`0x2D3908`), `0x486570` (`0x2D3928`), the integer (`0x2D3958`), the float (`0x2D3988`), `0x486480` (`0x2D3A08`), the text field (`0x2D3A48`), the channel (`0x2D3A98`), the swatch (`0x2D3B20`), the three-float line (`0x2D3BD0`), the curve (`0x2D3C78`); with their embedded items first (destroyed with 2), the colour (`0x2D3B48`: `+0x640`, `+0x61C`, `+0x5F8`, `+0x5D4`, `+0x5B0`, its menu `+0x18`), the vector (`0x2D3BF8`: `+0x654`, `+0x620`, `+0x5EC`, `+0x5B8`, its menu), the submenu item (`0x2D3AD8`: its menu), the window (`0x2D3CA0`: `+0x164`, `+0x14C`, `+0x130`, then `dbgmenu`'s destroy `0x2CA7A8`), `0x486388` (`0x2D3AB8`: the menu's destroy). Inside these functions' bytes sit their classes' setters and getters (`+0x14` the name, `+0x18` the pointer, `+0x1C`/`+0x20` a float range, `+0x24`/`+0x28` a scale and offset: the float item's value is scale × the float + offset (`0x2D39E8`), written straight (`0x2D39D8`)). `0x2D3A70` (no reference): a text field's text (`+0x18` emptied, then at most 15 characters copied). `0x2D3D00` and `0x2D3D58`: an object whose vtable at `+0x34` goes back to `0x486DF0`, freed on bit 0 (`0x486108`'s `+0x0C`; the card device base's `+0x2A4`). `0x2D3D30` (no reference): a sort comparator calling the function at gp+0x244C with the two pointed-to words.

## The comm byte cursors (`0x2D1EF8`–`0x2D2590`)

Each takes a cursor (a pointer to the write or read position), moves it and returns the bytes moved; words little-endian, byte by byte. Writers: a float (`0x2D1EF8`, from `$f12`), a word (`0x2D1F38`), three floats (`0x2D1F70`), four (`0x2D1FD0`), sixteen (`0x2D2030`, a matrix), a vector with w first then x, y, z (`0x2D2090`), a byte (`0x2D20F0`), a C string with its terminator (`0x2D2110`), a block (`0x2D21A0`: its word count, then that many bytes). Readers: a word (`0x2D2238`, also the camera's bound reader) and a float (`0x2D2280`, the same code), three, four, sixteen floats (`0x2D22C8`, `0x2D2350`, `0x2D23B8`), a vector with w first (`0x2D2420`, into `+0x0C` then x, y, z), a byte (`0x2D24B8`), a string (`0x2D24D8`: up to 1,000 bytes with the terminator into `0x4D43B8`, the 1,000th forced to 0, copied into a new block of that size tagged `Comm String`), a block (`0x2D2590`: an 8-byte header `Comm Data Block`, its count, the bytes into `Comm Data`).

## The card device's small methods

The PS2 card device (vtable `0x4868E8`, base `0x486B58`; [worldpainter-2.md](worldpainter-2.md)). The base: destructor `0x2D34B0` (vtable back, freed on bit 0), `+0x254` 0 (`0x2D34F8`), `+0xD4` 1 (`0x2D34E0`, both), `+0xDC`, `+0xE4` empty (`0x2D34E8`, `0x2D34F0`). The PS2 device: `+0x24` the port (`0x2D3500`); on the current port (`+0x0C`): `+0x18C` not a PS2 card (`0x2D3508`), `+0x1AC` usable (`0x2D3538`), **`+0x1BC` formatted (`0x2D3618`, `memcard_formatted`)**, `+0x1FC` changed (`0x2D3658`), `+0x204` the free-space text (`0x2D3678`); `+0x1B4(port)` a card there (`0x2D3568`: a PS2 card (`+0x184` false, `+0x194` always 0), formatted (`+0x1C4`) and usable (`+0x1A4`)); `+0x1DC`, `+0x1E4`, `+0x244` 0 (`0x2D3648`, `0x2D3650`, `0x2D36D0`); `+0x224` the slot count (`0x2D3698`, `+0x14`); `+0x22C` 2 ports (`0x2D36A0`); `+0x23C` forwards to `+0x234` (the port's name, `0x2D36A8`); `+0x25C` idle this tick (`0x2D36D8`, `+0x3C`). `0x2D36E0` (no reference): `memcard_port_result` of the current port; inside its bytes, the state (`+0x04`), an empty method, the listing count (`+0x54`) and the last libmc result (gp+0x868).

## Two machine classes' destructors

`fx_anger_destroy` (`0x2D4798`, the machine's `+0xAF0`) and `fx_sparks_destroy` (`0x2DA610`, `+0x470`), with the Rider as virtual base (the GCC 2 pattern of [backend-2.md](backend-2.md)): the rider's `+0x6E8`, `+0x6D0`, `+0x6C0` vtables put back (`0x488430`/`0x459790`/`0x488478`; `0x488620`/`0x459790`/`0x488668`) and, when not most derived, adjusted copies made on the stack; the anger's view records (`+0x04`) freed; the sparks' dust emitter (`+0x20`, its `+0x1F8` vtable `+0x24` with 3), particle record (`+0x24`) and spark block (`+0x28`) freed; the rider destroyed on bit 1, the memory freed on bit 0. Callers: `machine_destruct` and two copies in the AI (`0x109318`) and race (`0x126298`) areas.

## The slides' path line

`slide_path_debug_draw` (`0x2D8728`, from `slide_slot_draw` at `0x2D8C30`, the slot's path `+0x2E0`): a render state pushed (`+4` bits 2–6 = 1); behind gp+0x980: from the path's start (`+0xE0`), each record (10 bytes; the count is the float at `+0x100`): the place moved by twice its signed step bytes, the vertex's colour its bytes 3–5, its place the place (0x30-byte vertices at `0x4D5570`); the axis (bytes 6–8 × 1/127, normalised) and angle (byte 9 × 0.008213315, `0x49ED9C`) build an orientation that is then not used; drawn as one strip through the graphics manager's `+0x24C`. The state popped.

## The crowd's flipbook (`cCrowdAnim2D`)

`crowdanim2d_new` (`0x2DB400`, from `crowd_new`): `texanim_load`. `crowdanim2d_delete` (`0x2DB428`): `crowdanim2d_free`, freed on bit 0. `crowdanim2d_free` (`0x2DB5B8`): set 0's textures (the count at `0x44593C`, the ids from `0x4459D0`) released through the graphics manager's `+0x194`, the loaded file freed (`0x251D70`: freed when not null, answers 1). `crowdanim2d_player_new` (`0x2DB6A8`): 0x20 bytes tagged `cCrowdAnim2D`, `texanim_player_init`.

## The glow manager (`GameModule+0x18`)

The GameModule's load (`0x22FA04`) allocates 0x3010 bytes (a count and 256 records of 0x30), runs `glowman_base_new` (`0x2DBCA8`: count 0, the abstract vtable `0x487C78`, whose `+0x14` and `+0x1C` are `__pure_virtual`) and sets the vtable `0x487C50` (`+0x0C` `0x2F7C88`, `+0x14` `glowman_add`, `+0x1C` `0x2DC4D8`).
- **`glowman_add`** (`0x2DBEB8(manager, objects, count, clip)`, from `world_draw_object7_list` with clip 0 and 2): the view's matrices made first when the graphics manager's `+0x6B90` is clear (`0x37D4A8`). For each type-7 object: its box's centre in view space; its depth d (as an integer) of **25,000 or more skips it**; f = 1 below 18,000, else (25,000 − d) × 1/7000 (gp−0x3C60, −0x3C5C, −0x3C58). Its matrix by the view; for each mesh of its model (`+0x64`: the count `+4`, the list `+8`) each point (records of 28 bytes at the mesh's `+0x20`, count `+0x1C`: place, colour, size) in view space: w ≤ 0 skipped; g = 0 up to 500, (w − 500) × 0.0005000831 to 2499.6675, then 1 (gp−0x3C54, −0x3C50), times f; 0 skipped; else record n: its sort pair (n, (int) w) at `0x5374C0`; its corners the projected centre (x/w, y/w, z, 1/w) less and plus (size/w × the graphics manager's `+0x6AF0`, size/w × `+0x6B04`); with clip, each corner's outcode against `+0x6B70`–`+0x6B88` (a negative w inverts it), a shared bit skipping it; its colour (g × 128, the colour × 128). **No bound on the 256 records.**
- **`glowman_draw`** (`0x2DBCC0`, from `world_draw_object7_list`): with records, the pairs sorted (`qsort`, `glowman_compare` `0x2DBE90`: the larger depth first, far to near), a render state pushed (layer 7, the texture the graphics manager's `+0xF60`, blending and test bits as set there), its `+0x1C` (`0x2DC4D8`, the strips) and the state popped; the count back to 0.
- The state `glowman_draw` pushes (re-read 2026-10-12): clamped both ways (word 0 `|= 0xC`), the sorted bucket (word 1 bits 0–1 = 2) with the depth key 0x3FF (word 2 bits 10–28), layer 7, ALPHA_1 mode 5, ATST GREATER (bits 20–21 = 3) with AREF 0, Z writes off (bit 22), ZTST GREATER (bits 23–24 = 0), no second texture; its kind the state below's. The comparator (`0x2DBE90`, disassembled): the pairs' ints at `+4`, −1 when the first is larger, 1 when smaller, else 0. The loop over the model's meshes reads the first mesh's record each time (`*(list + 4)`), the same for every mesh; every model on the disc has one. **Ported** (`ssx3_fx::points`, `ssx3-game`'s `fx/points.rs`).
- `particle_textures_release` (`0x2DBC08`, a deleting destructor, from `0x195858` and `0x22FEE0`): the graphics manager's 81 particle textures (`+0xF50`) released and set −1.

## The unit statics

`0x2D3D88` and `0x2D45F8` (`.ctors` `0x43CA98`, `0x43CA9C`) run `0x2D26B0(1, 0xFFFF)` and `0x2D3DE8(1, 0xFFFF)`: the header's vector block (`0x4D47A0`…, `0x4D4DF0`–`0x4D516C`), the curve item's colours (`0x4D4D80`–`0x4D4DEC`), four (x, y) pairs at `0x4D4D60` ((0, 0.004), (40, 0.017), (80, 0.04), (120, 0.07)) and a table at `0x4A4E48` pointing at them (pairs 0x108, 0x20A, 0x30B, 0x409, …), and two words at `0x4A4EC0`. Partly read as `0x212830` is: who reads the pairs and the table isn't found.

# Tables

## ui-screens2

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x200260` | `ov_rewardslist_setup` | read | `rewardslist`, thread 0, HUD hidden (vtable `0x471E20`, built by no one). |
| `0x2002D0` | `ov_rewardslist_event` | read | Chosen: red, the flow's next (value 1); back: the flow's back. |
| `0x200B98` | `map_event_open` | read | An event open: a peak challenge not locked, or a medal there. |
| `0x208560`, `0x208580`, `0x2085A0`, `0x2085D0`, `0x208658`, `0x208680`, `0x2086A0` | `ov_map_object_made`, `ov_map_transition_in`, `ov_map_start`, `ov_map_exit`, `ov_map_answers`, `ov_map_input`, `ov_map_after_input` | read | The map overlay's wrappers of the map object. |
| `0x2084E0`, `0x208600`, `0x2086C0` | `ov_map_setup`, `ov_map_event`, `ov_map_update` | read | As frontend.md; the event sets `0x780`. |
| `0x20A528` | `ov_standings_chat` | read | A network message into the standings' chat. |
| `0x20A6F0` | `ov_event_default` | read | The base overlay's events: the game state's empty `+0x4C`. |
| `0x20BB00` | `ov_open_child` | read | Unused `ov_open` pushing each overlay as a child. |
| `0x20CBA0` | `ov_replay_menu_up` | read | `64replay` on the stack (no caller). |
| `0x20DC18` | `ov_yesno_quit_update` | read | Dialog 24 closes when an online pause timer runs out. |
| `0x20DE78`, `0x20DF58` | `ov_replay_object_made`, — | read | The replay menu's item values; its answers. |
| `0x20E980`, `0x20E9E8` | `ov_trophy_setup`, `ov_trophy_event` | read | `34trophy` (vtable `0x471AE8`, built by no one). |
| `0x20EB50` | `hudbar_widget_destroy` | read | The bar widget's destructor and its shared count. |
| `0x210988`, `0x210BA0`, `0x210C20`, `0x210D68`, `0x210E18`, `0x210E38`, `0x210F88`, `0x210FE8` | `ov_pm_setup`, `ov_pm_transition_in`, `ov_pm_add_line`, `ov_pm_update`, —, `ov_pm_event`, `ov_pm_keyboard_open_text`, `ov_pm_keyboard_open` | read | Overlay 40, the private message chat. |
| `0x2111E8`, `0x211268`, `0x2112B8`, `0x2113C8`, `0x211898`, `0x2119B8`, `0x211A50`, `0x211AF0`, `0x211B58`, `0x211B80`, `0x211C10`, `0x2120C8` | `ov_profilesave_setup`, `_rows`, `_rows_off`, `_rows_card`, `_help_all`, `_help_delete`, `_help_save`, `_finish`, `_exit`, `_answers`, `_event`, `_number_rows` | read | The profile save (36). |
| `0x212180`, `0x2121E0`, `0x212250`, `0x212328`, `0x212330`, `0x2123A8`, `0x212510`, `0x212550` | `ov_autosave_new`, `_setup`, `_update`, —, `_rows`, `_icon`, `_finish`, `_exit` | read | The autosave (37), unreachable from live code. |
| `0x2126C8`, `0x2127D0` | `ui_va_stub`, `list_clear_unused` | read | Stubs and dead helpers. |
| `0x212830` | `ui_module_statics` | partly read | The module's statics; open: the vector block entry by entry, the `0x4A48D0` table's reader. |
| `0x21C688`, `0x21C6C0`, `0x21C720`, `0x21C748` | `ov_base_new_copy`, `ov_new_copy`, `ov_base_destroy`, `ov_may_pause` | read | The overlay base. |
| `0x21C750`, `0x21C778`, `0x21C7E0`, `0x21C808`, `0x21C870` | `ov_oneoption_destroy`, `ov_oneoption_new_copy`, `ov_yesno_destroy`, `ov_yesno_new_copy`, `ov_yesno_update` | read | The one-option and yes/no classes. |
| `0x21C890`, `0x21C8B8`, `0x21C8E0`, `0x21C948`, `0x21C970`, `0x21C998`, `0x21CA08`, `0x21CA30`, `0x21CA58`, `0x21CA80`, `0x21CAA8` | `ov14_destroy`, `ov_replay_destroy`, `ov_replay_new_copy`, `ov_yesno23_destroy`, `ov_yesno24_destroy`, `ov_yesno24_new_copy`, `ov_yesno25_destroy`…`ov_yesno38_destroy` | read | Destructors and constructor copies. |
| `0x21CAD0`, `0x21CAF0`, `0x21CB28`, `0x21CB50`, `0x21CB88`, `0x21CBB0` | `ov_pda_destroy`, `ov_pda_new_copy`, `ov_msgcenter_destroy`, `ov_viewpopup_new_copy`, `ov_viewpopup_destroy`, `ov_viewpopup_transition_out` | read | The PDA, the message center and its view. |
| `0x21CBB8` | `msgrecord_init` | read | A message record's start; gp−0x994's setter and getter in its bytes. |
| `0x21CBE8`, `0x21CC88` | `hud_new_copy`, `hud_destroy` | read | The HUD. |
| `0x21CD10` | `ui_icon_flags_clear` | read | A byte's low nibble cleared. |
| `0x21CD28`–`0x21D180` (14) | `ov10_destroy`, `ov10_new_copy`, `ov11_…`, `ov22_…`, `ov12_…`, `ov13_…`, `ov35_…`, `ov_hiscorelist_new0`, `ov_hiscorelist_new_copy`, `ov_hiscorelist_destroy` | read | Destructors and constructor copies (above). |
| `0x21D1A8` | `font_printf_va` | read | `font_printf` over its own variadic arguments (no caller). |
| `0x21F9F8` | `hud_draw_collectibles` | read | HUD element 0x80: the collectibles icon and "%d/%d", popping green. |

## ui

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3972D8`, `0x397308` | `ui_accept_visitor`, `ui_accept_visitor2` | read | An element handed to a visitor's `+0x14`. |
| `0x3976C0` | `ui_engine_destroy` | read | The engine's parts destroyed. |
| `0x399280` | `ui_icon_set_texture` | read | An icon's texture by hash. |
| `0x3998D0`, `0x39A000`, `0x39A258`, `0x39A340`, `0x39A428` | `ui_listbox_set_wide`, `ui_listbox_add_wide`, `ui_listbox_selected_ascii`, `ui_listbox_set_ascii`, `ui_listbox_set_count` | read | The list box's choices. |
| `0x39B3C8` | `ui_menu_last_from` | read | The last stoppable item at or before i (no caller). |
| `0x39B888`, `0x39B8B8`, `0x39B9C0`, `0x39BD18` | `ui_pair_accept`, `ui_pair_find`, `ui_pair_free_children`, `ui_pair_tick` | read | The pair's visitor slots, children, tick. |
| `0x39BD90`, `0x39D410`, `0x39DA78`, `0x3A2E40` | `ui_progress_destroy`, `ui_scroll_destroy`, `ui_slider_destroy`, `ui_vector_destroy` | read | Element destructors. |
| `0x39C068`, `0x39C310` | `ui_thread_stop`, `ui_screen_main_thread` | read | Threads. |
| `0x39D498`, `0x39D4B8`, `0x39D570`, `0x39D9B8` | `ui_scroll_load`, `ui_scroll_draw`, `ui_scrollbar_set`, `ui_scrollbar_show` | read | The scroll bar. |
| `0x39DDD8` | `uisound_base_new` | read | The UI sound base's vtable. |
| `0x39DEE0`, `0x39DFF0`, `0x39E010`, `0x39E058` | `uistate_destroy`, `uistate_exit`, `uistate_start`, `uistate_end` | read | The base state. |
| `0x39E5E0`, `0x39E6B0`, `0x39F308` | `uistack_setup_again`, `uistack_any_in_phase`, `uistack_set_drawn_chain` | read | The stack's bookkeeping. |
| `0x3A0B80`, `0x3A0C40` | `ui_text_size`, `ui_text_line_count` | read | The text's size; its line count. |
| `0x3A0E20`, `0x3A0E60`, `0x3A14A8`, `0x3A1548`, `0x3A1748`, `0x3A17D0`, `0x3A1AE0`, `0x3A1BB8` | `ui_scrolltext_font`, `_set_stick`, `_grow`, `_append_ascii`, `_add_line`, `_set_ascii`, `_remove_line`, `_line` | read | The scrolling text. |
| `0x3A1BF0`, `0x3A1D70`, `0x3A1F08`, `0x3A2550`, `0x3A2718` | `ui_draw_texture_box`, `_fill`, `_tiled`, `_xform`, `_tiled_xform` | read | Texture helpers nothing calls. |
| `0x3A2EE8`, `0x3A3878` | `ui_vector_set_colour`, `ui_vector_tick` | read | The vector's colour, tick. |
| `0x3A3A58` | `ui_identity_stub` | read | Returns its argument. |
| `0x3A3A98` | `ui_unit_statics` | read | The UI unit's statics: the vector block, the sound base object, the shadow offset. |

## slides

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2D00F8` | `dbgitem_colour_input` | read | The colour item's input. |
| `0x2D0118`, `0x2D0170`, `0x2D0178`, `0x2D0228` | `dbgitem_vec3_new`, —, `dbgitem_vec3_measure`, `dbgitem_vec3_draw` | read | A three-float line. |
| `0x2D02D0`, `0x2D0410` | `dbgitem_vector_new`, `dbgitem_vector_input` | read | A unit-vector editor (no caller). |
| `0x2D0530`, `0x2D0608`, `0x2D0630`, `0x2D0A70`, `0x2D0C20` | `dbgitem_curve_new`, `_unfocus`, `_input`, `_measure`, `_draw` | read | A curve editor (no caller). |
| `0x2D1468`, `0x2D1518` | `dbgwindow_new`, `dbgwindow_new_text` | read | A message window (no caller). |
| `0x2D1EF8`–`0x2D2590` (18) | `comm_write_float`, `_word`, `_vec3`, `_vec4`, `_matrix`, `_vector_wfirst`, `_byte`, `_string`, `_block`; `comm_read_word`, `_float`, `_vec3`, `_vec4`, `_matrix`, `_vector_wfirst`, `_byte`, `_string`, `_block` | read | The comm byte cursors. |
| `0x2D26B0`, `0x2D3D88`, `0x2D3DE8`, `0x2D45F8` | `slides_unit_statics`, `slides_unit_ctor`, `unit_statics_2d3de8`, `unit_ctor_2d45f8` | partly read | Two units' statics; open: the readers of `0x4D4D60` and `0x4A4E48`. |
| `0x2D34B0`–`0x2D36E0` (20) | `memcard_base_destroy`, …, `memcard_result_current` | read | The card device's small methods (above). |
| `0x2D3720`–`0x2D3D58` (27) | `dbgitem_nop44`, the item destructors, `dbgitem_string_set`, `obj486108_destroy`, `cmp_thunk_gp244c`, `memcard_base_2a4_destroy` | read | Debug items' methods (above). |
| `0x2D4798`, `0x2DA610` | `fx_anger_destroy`, `fx_sparks_destroy` | read | Two machine classes' destructors. |
| `0x2D8728` | `slide_path_debug_draw` | read | A slide's path as a line (debug flag). |
| `0x2DB400`, `0x2DB428`, `0x2DB5B8`, `0x2DB6A8` | `crowdanim2d_new`, `_delete`, `_free`, `_player_new` | read | The crowd's flipbook. |
| `0x2DBC08` | `particle_textures_release` | read | The 81 particle textures released. |
| `0x2DBCA8`, `0x2DBCC0`, `0x2DBE90`, `0x2DBEB8` | `glowman_base_new`, `glowman_draw`, `glowman_compare`, `glowman_add` | read | The glow manager (type-7 objects' points). |

## What other docs have wrong

- luno-2.md, `ov_open`'s ids: **17 is `0x4746E8`** (the replay menu; `li v0, 0x11` at `0x20B208`), and 18, 19 (with 34, 36, 37) are the ones built by their own constructors; it gives 18 `0x4746E8` and 17 among the constructed.
- ui.md's row for `0x39E1D8` (`uistate_notify_default`, "a child's news: its transition in again"): it is the state's `+0x6C`, which activates the element it is given (`+0x3C(1)`); the base start passes the first screen's root. A child's news is `+0x8C`.
- frontend.md, the event map's fields: `0x200B98` doesn't write `+0x140`; it answers whether the event is open (a peak challenge unlocked, or a medal), and its caller stores that.
- frontend.md and fe-screens-4.md read the card device's `+0x1BC` as "room"; it is the current port's formatted flag (`memcard_formatted`).
- frontend.md, *The map over a race*: `ov_map_event` sets bit 7 with phase 7 (`0x780`).
- scripts.md row `0x2D4798`, `0x2DA610`: the classes are the anger mark and the sparks (`fx_anger_init`, `fx_sparks_init`).
- ui.md, threads: `+0x12` is a byte; `+0x13` holds the running and main bits.

## For the port

- **The replay menu's item values** (`ov_replay_object_made`, `0x20DE78`): deviations.md's Replays row says their `+0x18` setter wasn't found and the port picks by place; it is the overlay's `+0x94`: `option_savereplay` 0, `option_exitreplay` 1, `option_continue` 2. Ported (2026-10-12).
- **HUD element 0x80** (`hud_draw_collectibles`): ported 2026-10-12 (`ssx3_hud::draw::draw_collectibles`); the game draws `collectibles_icon` at layout 57 and "%d/%d" of the event's collectibles found and in all, popping (green) over the first 0.44 of message 0x31, and only once the event's sections are in (`section_event_loaded`).
- `ui_scrolltext_append_ascii` drops the character before a break when a line has no space; `ui_scrolltext_remove_line` leaks the removed string (no visible effect).
- Online only (the port has none): the in-race chat (standings, overlay 40) and dialog 24 closing when a pause timer runs out.
- The autosave overlay (37) and its exits are unreachable from live code; nothing to port.

## Left

Nothing in the three lists is left skimmed. Partly read: the static constructors `0x212830` and `0x2D26B0`/`0x2D3DE8` (the vector blocks entry by entry; the readers of `0x4A48D0`, `0x4A4E48`, `0x4D4D60`).
