# Saves, second pass: the card manager's states, the modes' tails, the loading screens' states

The functions in `0x23C1B0`–`0x248000` that [gameflow.md](gameflow.md) left skimmed or partly read (round of 2026-10-12): 213 functions, read as PLAN.md §4 asks (decompiled one at a time, the small ones disassembled; constants and gp words resolved; callers found with `code-calls`; vtable slots mapped from the words that point at them). gameflow.md's *The memory card and the saves* stays the reference for the manager's fields, the files and the save formats; this doc adds every state's step and enter, the helpers, and the rest of the range (the modes' and game states' destructors, the race's manager wrappers, the uncalled copies of the GameModule's tick, the loading screens' UI states, the render toggles debug menu).

## The memory card manager (`MCManager`)

**Its fields beyond gameflow.md's table**:

| Field | |
|---|---|
| `+0xBC` | a save job under way (set by `mc_begin_search` and state 0x14's step; cleared on failure) |
| `+0xC0` | a second job flag (cleared with `+0xBC`) |
| `+0xC4` | the format question answered once (state 0xA) |
| `+0xC8` | a rescan pending: the port's card changed (`memcard_changed`, device `+0x1FC`) |
| `+0xCC`, `+0xD0`, `+0xD4`, `+0xD8` | rebuilt each tick in states 7 and 0x1D: **the slot can take a save** (a usable card, the slot neither bad, corrupt nor short of room), **the slot holds a loadable save** (a formatted card, the slot used, neither bad nor short of room), the slot holds a save (0 in 0x1D), and "these are valid" |
| `+0xDC` | set by state 0x13 (done) |
| `+0xE0` | cleared when a port is chosen |
| `+0xE4`, `+0xE8` | bytes written, bytes read so far (`+0xE8` = 0x4D at a load's start) |
| `+0xEC` | the kind's slot count (4 replays, 6 profiles, 1 settings), capped by the device's (6) |
| `+0xF0` | the file's size (`mc_set_save_size`) |
| `+0xF8` | the slot; `+0x100` the slot and port choices wrap |
| `+0x104` | cleared with the device |
| `+0x10C` | the progress, written (or read) ÷ size |
| `+0x118` | a file open |
| `+0x11C`–`+0x12C` | five front-end flags (setters at `0x2446E8`'s range): `+0x11C` a profile with no room is an error (state 0x17), `+0x120` an unformatted card is offered formatting (0x27), `+0x124` no card is an error (4), `+0x128` a changed card is reported (0x38), `+0x12C` a lost card restarts the scan |
| `+0x134` | the save's directory name (`%s-%s%04d`, state 0xF) |
| `+0x234` | the slot's line from the device (`memcard_slot_text`: its title, or "empty", "corrupt"…); `+0x276` a title (the front end's, compared with each slot's, 0x2446C8) |
| `+0x338`, `+0x33C`, `+0x340` | a port scan pending; ticks to the next port scan (5); set by the start |
| `+0x344` + 0xE0·p | the port's record: `+0x00` a card there, `+0x04` formatted, `+0x08` usable, `+0x0C` sound, `+0x10` its free KB, `+0x14` a total (written by nothing found), `+0x18` its name (200 bytes; `memcard_port_name`) |
| `+0x424` | the port count, cached: the device's (2) **capped at 1**, so only the first slot (port 0) is ever scanned |
| `+0x428`, `+0x42C`, `+0x430` | the port in use, the port found, the port last scanned (−1 none) |
| `+0x43C`, `+0x440` | the card's flags (`mc_card_flags`), and "the front end has them" |
| `+0x444` | the port the flags were taken on |
| `+0x438` | the slot a clean-up has reached (state 0x2C) |

**The card's flags** (`mc_card_flags`, `0x2419F8`; recomputed only while the port found is the port in use): bit 0 not a PS2 card (`memcard_not_ps2`), bit 1 two device answers that are always false here (`+0x19C`, `+0x1DC`), bit 2 **no room**: no save on the card (`memcard_used_slots` 0) and its free KB below what a save needs (`memcard_save_kb`), bit 3 **no usable card** (`memcard_port_usable` false), bit 4 **unformatted** (`+0x1BC`, the current port's `memcard_formatted`, false; `+0x1D4` is always true).

**The callbacks** the front end fills (`+0x00`–`+0xB0`; [frontend-online.md](frontend-online.md)'s card states): what each answers is the front end's; their use here: `+0x00` a write starts, `+0x04(left)` more to write, `+0x08` written, `+0x0C` the save done, `+0x10` the save failed, `+0x14` a load starts, `+0x18` the load's wait, `+0x1C(left)` more to read, `+0x20` the data checks (checksum), `+0x24` the load failed, `+0x28` loaded, `+0x2C` a read error, `+0x30` (state 0x1B), `+0x34` a delete failed, `+0x38` (state 0x26), `+0x3C` no card, `+0x40` (0x25), `+0x44`, `+0x48` the format question and its failure, `+0x4C` (0xC, 0x29), `+0x50` (0x2A), `+0x54` (0x18, 0x2B), `+0x58` (5, 0x30), `+0x5C` (0x17), `+0x60` (0x15), `+0x64` **a save wanted**, `+0x68` **delete chosen** / another prompt's yes, `+0x6C` **back** (the job given up), `+0x70` **overwrite chosen**, `+0x74`, `+0x78` **a load wanted**, `+0x7C`, `+0x80` next and previous port, `+0x84` **start again** (the card's state re-taken), `+0x88` format chosen, `+0x8C` (0x16), `+0x90` (0x32), `+0x94` (0x34), `+0x98`, `+0x9C` the port's card found or not (0x36), `+0xA0` (0x37), `+0xA4` (0x1D, each tick), `+0xA8` (0x38), `+0xAC` (a scan started), `+0xB0` (the card's flags changed: its answer is `+0x440`). The defaults (`0x244738`–`0x244750`): nothing, 0, 1, 0.

### Entering a state (`mcman_set_state`, `0x23CE10`, vtable `+0x0C`)

Each case sets `+0x130` to the new state at its end (cases 0x32, 0x34 don't; 0x33 sends itself to 0x35 when the device is busy). The busy flag gp−0x498 is set while a file operation runs and cleared at its end. Waits are in ticks (`+0x108`); "the timer" is `+0x110` = 1.0 counting at `+0x114` = 1/60 (all the rates at gp−0x5150…−0x5124 are 0.01667).

| State | Enter |
|---|---|
| 1 idle | busy cleared; the tick mode 1 (`mc_set_tick_mode`: a 60-tick wait, the timer); `+0xC4`, `+0xBC`, `+0xC0` cleared, the profile slot `+0xFC` −1 |
| 2 | wait 90, the timer |
| 3 | unless the device is busy or a scan is pending: the port in use selected (device `+0x2C`), a scan pending |
| 4 | callback `+0x3C` |
| 5, 0x30 | callback `+0x58` |
| 6 | `+0xC8` cleared; the device's listing with the search pattern (`memcard_scan_wide`, `+0x1B4`) |
| 9, 10 | callbacks `+0x44`, `+0x48`; the timer |
| 0xB | busy; the device's format (`+0x44`); the timer; wait 120 |
| 0xC | callback `+0x4C`; busy cleared |
| 0xD | busy; the title (`mc_set_title` with `+0xF8`); the progress and `+0xE4` cleared; wait 0 |
| 0x23 | wait 0 |
| 0xE | `+0xC0` = 1; busy; **the slot's save deleted** (`memcard_delete_slot`, `+0xF8`) |
| 0xF | the directory's name into `+0x134`: `%s-%s%04d` of the product code (`BESLES-51697`), the kind's name and the number (the slot + 1; for the settings the kind name and 1); the icon's directory `data/icon` (`memcard_set_icon_dir`); busy; `+0x118` = 1; **the directory and icon made** (`memcard_make_save_dir_wide`) |
| 0x11 | callback `+0x00`; wait 60 |
| 0x13 | busy cleared; `+0xDC` = 1; the profile slot −1 |
| 0x14, 0x27, 0x29, 0x2A, 0x2B, 0x37, 0x38 | callbacks `+0x10`, `+0x48`, `+0x4C`, `+0x50`, `+0x54`, `+0xA0`, `+0xA8`; busy cleared |
| 0x15, 0x16, 0x17, 0x25 | callbacks `+0x60`, `+0x8C`, `+0x5C`, `+0x40` |
| 0x18 | `+0xC0` = 1; the timer; callback `+0x54` |
| 0x19 | `+0xC0` = 1; wait 60; busy; **the slot's save deleted** |
| 0x1B | `+0xC0` cleared; busy cleared |
| 0x1C | `+0xC0` cleared; callback `+0x34`; busy cleared |
| 0x1F | the timer; **the slot's line** (`memcard_slot_text`, `+0x74`) into `+0x234`; the progress cleared, `+0xE8` = 0x4D; callback `+0x14` |
| 0x20 | wait 60; callback `+0x18` |
| 0x24 | callback `+0x24`; wait 0 |
| 0x28 | busy; the timer; wait 120; the device's format |
| 0x2C | busy; the timer; wait 60; `+0x438` = 0 |
| 0x2D, 0x2E | busy cleared |
| 0x31 | `+0xC8` cleared; the port in use selected (`mc_select_port`); a scan pending |
| 0x32 | the port found = the port in use; its record refreshed (`mc_port_refresh_found`); the record's `+0x10` cleared when the device says the card isn't usable (`+0x1AC`); callback `+0x90` |
| 0x33 | `+0xC8` cleared; device busy → 0x35; else the listing with the pattern |
| 0x34 | callback `+0x94` |
| others (7, 8, 0x1A, 0x1D, 0x1E, 0x21, 0x22, 0x26, 0x2F, 0x35, 0x36) | nothing |

### The full tick (`mcman_tick_states`, `0x23D6B0`)

Nothing in state 1. Otherwise `+0xCC`–`+0xD8` cleared and the device polled (`+0x1C`). Unless the device is idle in a failure state (0x14, 0x24, 0x25, 0x1C, 0xC): in states 7 and 0x1D the four slot answers (`+0xCC`–`+0xD8`, above) are taken; a change of card on the current port (`memcard_changed`) sets `+0xC8` and is acknowledged (`memcard_ack_change`). **The port watch**, with the device idle, outside those failure states and the scan states 0x31–0x36, and a port scanned: a record not yet marked present with no card there is cleared, and for the port in use, unless the front end is in a job (callbacks `+0x74`, `+0x64`, `+0x78`, `+0x68`, `+0x88`, or `+0xBC`, `+0xC0`), the next port is tried (`mc_port_next`); a card there on the port in use enters 0x31, on another refreshes its record; a record marked present whose card went is cleared, else refreshed. Then, idle: a pending scan is taken (`+0x338` cleared, the next port scan in 5 ticks); in 7 and 0x1D the front end's `+0x7C`/`+0x80` move to the next or previous port with a card, which starts a scan of it (`mc_scan_start`). **Every 5 ticks** in states 7, 0x16, 0x14, 0x1D, 4, 0x17, 0x18, 9 and 0xA, with the device idle and no scan pending: the next port after the last scanned (of the one counted) is selected, a scan pending, and the port in use re-selected if it differs. Then the state's step (the jump table `0x47BDA0`, states 2–0x38).

**The light tick** (`mcman_tick_light`, `0x23D538`, tick mode 1): the device polled; a pending scan waits for the device, then is cleared; the port count cached; when the device is idle, back to the full tick (mode 0) and, outside 0x31–0x34 and 0x36, state 3; then 0x31, 0x33 and 0x36 run their steps.

### The states' steps

"Idle" is the device not busy (`memcard_busy`); "an error" the device's (`memcard_error`). "Back" is callback `+0x6C`, "start again" `+0x84` (→ `mc_restart`), "give up" `mc_give_up`.

| State | Step |
|---|---|
| 2 | the wait counted down, then 3 |
| 3 | `mc_check_card`: once idle, with a job or a load wanted and a changed card reported (`+0x128`, `+0xC8`): 0x38. Else the card's flags (`mc_card_changed`): changed, with no card 4 (when no card is an error or a job runs), 5 not PS2, 0x27 unformatted (when offered), a new card refreshed and scanned (0x33/0x35); unchanged with a rescan pending: the rescan (`mc_scan_start`). Then: no card 0x31 (no job); a formatted card 6 (no job) or 7 (a job); unformatted 0x1D (no job) or 7 |
| 4 (no card) | idle: back → give up (1); start again → `mc_restart` |
| 5 (not PS2) | the same |
| 6 (scanned) | the wait, idle: with a rescan pending, as 3 (→ 0x38, 6); with no job: no card → 4 when it matters, else the port refreshed and 0x1D; not PS2 → 0x24 when a load is wanted, else 5; else refreshed and 0x1D. With a job: not PS2 → 0x14; a formatted card with no saves and less room than a save → 0x15; else refreshed and 7 |
| 7 (ready) | `mc_ready`, below |
| 9 (overwrite?) | idle: no card 4; an error 0x14; `+0x70` (overwrite) → 0xD; back → 1 |
| 0xA (format?) | with a scan pending, back → give up, `+0x88` → asked once (`+0xC4`); else no card 4, the port failed (`memcard_port_failed`) 0xC, asked → 0xB, else the same callbacks |
| 0xB (formatting) | the wait, idle: the port failed → 0xC, else 0xD |
| 0xC (format failed) | back → give up, the port re-selected, a scan pending |
| 0xD (save) | the slot holds a save, or a broken one → 0xE (deleted first), else 0xF |
| 0xE (deleting) | idle: an error 0x14, else 0xF |
| 0xF (making the directory) | idle: no error → 0x10; the card full (`memcard_full`, −11) → 0x37, else 0x14 |
| 0x10 | the progress; an error → `mc_abort`; else 0x11 |
| 0x11 (writing) | the wait and the progress; when the device's part is written (`memcard_write_done` answers 1): all written → the file closed (`mc_close_file`), callback `+0x08`, 0x12; else `+0x04` with what is left, a 0 answer aborting; an error → `mc_abort` |
| 0x12 | the wait, idle: an error 0x14; at 0 callback `+0x0C` and 0x13 |
| 0x13 | 1 |
| 0x14 (save failed) | idle: back → give up; start again → the job kept (`+0xBC` = 1), `mc_restart`, the flags' owner cleared |
| 0x15 (no room) | idle: back → give up; start again → `mc_restart` |
| 0x16 (slot broken) | idle: no card 4 (unless scanning); back → give up; start again → `mc_restart`; `+0x68` → the slot's line, 0x19 (delete it); `+0x70` → 0xD |
| 0x17 (no room for a profile) | idle: start again → `mc_restart`; back → give up |
| 0x18 (delete?) | idle: no card 4; an error 0x1C; `+0x68` → 0x19; back → give up |
| 0x19 (deleting) | idle: an error 0x1C, else 0x1A |
| 0x1A | the wait; meanwhile the port re-selected each tick; then idle: an error 0x1C, else 0x1B |
| 0x1B | idle: callback `+0x30` → 6 |
| 0x1C (delete failed) | idle: back → give up |
| 0x1D (unformatted or no job) | `mc_load_check`: with a scan pending nothing; the card's flags as in 3 (0x27, 5, 0x17 when profiles need room; no card → 4 when it matters); a rescan; no card and no job → 0x31; then callback `+0xA4`, and still in 0x1D: a load wanted → 0x1F when the slot holds a loadable save (`+0xD0`), else 0x24 with no card, 0x25 with an empty or broken slot (nothing while it is merely short of room); a delete chosen and `+0xD4` → the slot's line, 0x18; back → 1 |
| 0x1E | idle: no card 4; a load wanted → 0x1F; back → 0x1D |
| 0x1F (load) | an error → 0x24 and `+0x2C`; else 0x20 |
| 0x20 (reading) | the wait, the progress (`memcard_listed_size` ÷ size); an error → 0x24, `+0x2C`; the read done (`memcard_read_done` 1): more to read → `+0x1C` with the rest (0 aborts); all read → `+0x20` checks it: good → the file closed (`mc_load_close`), 0x21; bad → the slot marked bad (`memcard_slot_set_bad`) and `mc_load_failed`; not done but an error → 0x24, `+0x2C` |
| 0x21 | the wait, idle: an error 0x24 and `+0x2C`; at 0 → 0x22 |
| 0x22 | at 0 and idle: an error → 0x24, `+0x2C`; else 0x23 and `+0x28` (loaded) |
| 0x23 | 1 |
| 0x24 (load failed) | idle: back → 3; start again → 6 |
| 0x25 | idle: back → give up; start again → `mc_restart`; else callback `+0x68` |
| 0x26 | give up, callback `+0x38` |
| 0x27 (unformatted: format?) | idle: no card 4; `+0x88` → 0x28; back → give up; start again → `mc_restart` |
| 0x28 (formatting) | the wait, idle: the port failed → 0x29, else 0x2A |
| 0x29 | back → 1, the port re-selected, a scan pending |
| 0x2A | 6 |
| 0x2B (clean up?) | idle: no card 4; `+0x68` → 0x2C; back → 6; else the port re-selected |
| 0x2C (cleaning) | the wait, idle: an error 0x2D; each slot from `+0x438` below the used count deleted when broken, one a tick; then 0x2E |
| 0x2D | 1 |
| 0x2E | 6 |
| 0x2F | the manager reset (`mc_reset`) |
| 0x30 | idle: start again → `mc_restart`; back → give up |
| 0x31–0x38 | gameflow.md's: 0x31 → 0x32 once idle; 0x32, 0x34 nothing; 0x33 → 0x34, 0x35 → 0x33 once idle; 0x36: the port's card usable → refreshed, callback `+0x98`, else state 2, `+0x9C`; 0x37 and 0x38 wait for `+0x6C`, then 3, or give up (0x38: and `+0xC8` cleared, `mc_scan_start`) |

**`mc_ready`** (state 7, `0x23F570`), the card ready: nothing while scanning; a reported card change with `+0xC8` → 0x38. The card's flags: unless a save is wanted, a change sends no card to 4, unformatted to 0x27, bit 1 to 0x30, not PS2 to 5, no room to 0x17. A rescan pending: taken. Back → 1. No save wanted: `+0x68` (delete) with a save in the slot (`+0xD4`) → its line, 0x18. **A save wanted** (`+0x64`), the timer started: when the slot can't take a save (`+0xCC` clear): broken → 0x16, short of room → 0x17, no usable card → 0x14, then the delete check; else (the card formatted): an empty slot with less room than a save → 0x15 (the device's `+0xCC` answers −1, so otherwise on); **another slot holding a save with the same title** (the front end's `+0x276` against each of 6 slots' lines, `0x3DB900`) → 0x37; the slot holding a save → its line, 9 (overwrite?); else 0xD (save). An unformatted card → 10.

So **a save into an occupied slot asks before overwriting** (9), **a save whose title is already on the card elsewhere asks** (0x37), and **an old save in the slot is deleted before the new directory is made** (0xD → 0xE → 0xF).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x23C1B0` | `gmhandler_points_results` | read | Read in [challenges.md](challenges.md) (handler 7's results). |
| `0x23C728` | `mcman_exists` | read | Whether the manager has been made (gp−0x49C ≠ 0); from `0x227FE8`. |
| `0x23C738` | `mcman_destroy` | read | Its vtable `+0x14` (delete, 3), gp−0x49C cleared; from `0x1D5900`. |
| `0x23C770` | `mc_is_idle` | read | State 1. Its range: state 0x23; `+0xDC`; the busy flag gp−0x498. |
| `0x23C7A8` | `mc_card_problem` | read | The card's flags have any bit but 2 and 5–8 ([fe-screens-1.md](fe-screens-1.md)). |
| `0x23C900` | `mc_read_slot` | read | `(m, a, b, size)`: the device's `memcard_read_slot` (`+0xEC`) with the caller's arguments, `+0xE8` = size; from the replay menus (`0x1D5E38`). |
| `0x23C948` | `mc_load_close` | read | The device's `memcard_load_close` (`+0x104`); from state 0x20. |
| `0x23C978` | `mc_set_save_size` | read | `memcard_set_save_size` (`+0x9C`), and `+0xF0`. |
| `0x23C9C0` | `mc_begin_search` | read | `(m, kind, profile slot)`, the front end's (6 callers): the kind, tick mode 1, `+0xFC` the profile slot, **`+0xBC` = 1**, the slot count and size by kind (4 and 0x80000; 6 and `save_profile_size`; 1 and `save_settings_size`), the pattern `%s-%s*` (product code, kind name) into `+0x1B4`. `mc_begin` (`0x23C7C8`) without the job flag. |
| `0x23CAF8` | `mc_close_file` | read | With a file open (`+0x118`), the device's `memcard_close_file`. |
| `0x23CB30` | — | read | `mc_set_save_size`; from `0x1D54D0`. |
| `0x23CE10` | `mcman_set_state` | read | The enters above. |
| `0x23D448` | `mc_set_tick_mode` | read | `+0xB8`; mode 1 also a 60-tick wait and the timer. 13 callers. |
| `0x23D480` | `mcman_create_device` | read | `memcard_ps2_create` into `+0x434`, the timer, `+0x104` cleared. |
| `0x23D4C0` | `mcman_delete_device` | read | `memcard_ps2_delete`, `+0x434` cleared. |
| `0x23D538` | `mcman_tick_light` | read | Above. Its range also holds `mc_card_flagged` (flags but 2 and 4 set, unless `+0x440`). |
| `0x23D6B0` | `mcman_tick_states` | read | Above. |
| `0x23E140`, `0x23E198`, `0x23E370`, `0x23E3C8`, `0x23E1A0`, `0x23E1F8`, `0x23E298`, `0x23E300` | `mc_state31`, `mc_state32`, `mc_state33`, `mc_state34`, `mc_state35`, `mc_state36`, `mc_state37`, `mc_state38` | read | States 0x31–0x38. |
| `0x23E3D0`, `0x23E418`, `0x23E6F8`, `0x23EA58`, `0x23EAD8` | `mc_state2`, `mc_check_card`, `mc_state4`, `mc_state5`, `mc_state6` | read | States 2–6. |
| `0x23E778` | `mc_pick_state` | read | No caller: a state from the device's answers (no usable card: 4 unless already, or 5; usable: 6 when asked, else 7 with a job or 0x1D). |
| `0x23E908` | `mc_give_up` | read | Busy cleared; a job under way (`+0xBC`) cleared and `mc_abort(…, 0)`; `+0xC0`, `+0xC4` cleared, `+0x440` = 1; state 1. 15 callers. |
| `0x23E968` | `mc_restart` | read | With no job: the flags' owner cleared (`+0x440`), and with `+0x12C` port 0 chosen and taken (`mc_take_port`), state 0x31; else `mc_refresh_scan` when the card has a problem (`mc_card_problem`), else a scan (`mc_scan_start`). With a job: busy cleared, an open file closed (`memcard_ask_close`), state 2. |
| `0x23EA28` | `mc_no_card` | read | State 4. |
| `0x23EE40`, `0x23EF28`, `0x23EFD0`, `0x23F1B0`, `0x23F028`, `0x23F0B0`, `0x23F130`, `0x23F1E0`, `0x23F278`, `0x23F310`, `0x23F3D0`, `0x23F450`, `0x23F570` | `mc_state0a`, `mc_state0b`, `mc_state0c`, `mc_state13`, `mc_state14`, `mc_state15`, `mc_state17`, `mc_state0d`, `mc_state0e`, `mc_state0f`, `mc_state10`, `mc_state11`, `mc_ready` | read | The states above. |
| `0x23F9B8` | `mc_take_port` | read | A port different from the flags' (`+0x444`) clears the flags; then `mc_select_port`. |
| `0x23F9F0` | `mc_set_port` | read | `+0x428`. |
| `0x23F9F8` | `mc_select_port` | read | `+0x42C` and the device's port (`memcard_select_port`). |
| `0x23FA30` | `mc_reset` | read | `+0x430` −1, `+0x42C`, `+0xBC`, `+0xC0`, `+0xC4` cleared, state 0, tick mode 1 ([fe-screens-1.md](fe-screens-1.md)). |
| `0x23FA90`, `0x23FB48`, `0x23FBE0`, `0x23FC18`, `0x23FD48`, `0x23FDD8`, `0x23FE98`, `0x23FEC8`, `0x23FF88`, `0x240008`, `0x2401A8`, `0x2404A8`, `0x240560`, `0x240640`, `0x2406D8`, `0x240738`, `0x240838`, `0x2408A0`, `0x240988`, `0x240A60`, `0x240B08`, `0x240B68`, `0x240B98`, `0x240C68`, `0x240D88`, `0x240DB8`, `0x240DE8`, `0x240E08` | `mc_state12`, `mc_state24`, `mc_state26`, `mc_state16`, `mc_state25`, `mc_state22`, `mc_state23`, `mc_state1e`, `mc_state1f`, `mc_state20`, `mc_load_check`, `mc_state21`, `mc_state18`, `mc_state19`, `mc_state1c`, `mc_state1a`, `mc_state1b`, `mc_state09`, `mc_state27`, `mc_state28`, `mc_state29`, `mc_state2a`, `mc_state2b`, `mc_state2c`, `mc_state2d`, `mc_state2e`, `mc_state2f`, `mc_state30` | read | The states above. |
| `0x240E88`, `0x240ED8`, `0x240F28` | `mc_write`, `mc_write_wide`, `mc_write_slot` | read | Busy; the device's `memcard_write`, `…_wide`, `…_slot` (`+0x124`, `+0x12C`, `+0x134`) with the caller's arguments; `+0xE4` = the first part's size. |
| `0x240F78` | `mc_close_now` | read | The device's `memcard_close_now` (`+0x64`). |
| `0x240FA8` | `mc_slot_count` | read | min(`+0xEC`, the device's slot count, 6). |
| `0x241010` | `mc_write_more` | read | `+0xE4` += the size; busy; `memcard_write_more`. |
| `0x241058` | `mc_abort` | read | `(m, fail)`: busy cleared, an open file closed; with `fail` tick mode 0 and state 0x14. |
| `0x2410D8` | `mc_read_more` | read | `+0xE8` += the size; `memcard_read_more`. |
| `0x241118` | `mc_load_failed` | read | `memcard_ask_load_close`, state 0x24, callback `+0x2C`. |
| `0x241258` | `mcman_start` | read | gameflow.md's: also `+0x340` = 1, `+0xDC`, `+0x42C`, `+0xF8` cleared, `+0x444`, `+0x430`, `+0xFC` −1, port 0 taken, a scan pending, state 2, the device polled. |
| `0x2412D8`, `0x241418` | `mc_port_next`, `mc_port_prev` | read | The next (previous) port with a usable card, wrapping with `+0x100`; a different one is taken; `+0xE0` cleared. With one port counted they change nothing. |
| `0x241550`, `0x241598` | `mc_slot_prev`, `mc_slot_next` | read | `+0xF8` down (up) by one within the slot count; at an end, with `+0x100`, to the other end. |
| `0x241800`, `0x2418C8` | `mc_free_text`, `mc_total_text` | read | With the port's record complete (`+0x00`, `+0x04`, `+0x08`, `+0x0C`): `%d %s` of `+0x10` and `Free`, of `+0x14` and `Total` (English, not localised). Between them `0x2418B0`, the port's free KB. |
| `0x2418B0` | — | read | The port's record `+0x10`. |
| `0x241998` | `mc_port_count` | read | The device's port count, cached in `+0x424`, **capped at 1**. |
| `0x2419F8` | `mc_card_flags` | read | The flags above. |
| `0x241BB0` | `mc_card_changed` | read | The flags taken; when they changed, callback `+0xB0`'s answer into `+0x440`; true when changed and the front end didn't take them. |
| `0x241E88` | `mc_port_refresh_found` | read | `mc_port_refresh` on the port found. |
| `0x241EA8` | `mc_scan_start` | read | Callback `+0xAC`; state 0x33, or 0x35 while busy. |
| `0x241F28` | `mc_refresh_scan` | read | The scan flag cleared; state 2 when idle, else 3. |
| `0x241FA0` | `mc_port_refresh` | read | `(m, port)`: the record's four flags set, its name cleared; not a PS2 card or the two always-false answers → `+0x00` cleared; unformatted → `+0x04` cleared; else (`+0x1CC`, always true) for the port found its free KB into `+0x10` and the port's name into `+0x18` (`memcard_port_name`, 100 characters). |
| `0x2423A0` | `mcman_delete` | read | The vtable `0x47C628` put back, busy cleared, freed on bit 0. |

## The rest of the area

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2423D8` | `occluder_man_init` | read | The occlusion manager's fields (`+0x00`, `+0x04`, `+0x108`, `+0x10C`) cleared ([render.md](render.md)). |
| `0x242BE8` | `stream_pause_new` | read | `GenericStreamPause` (4 bytes, tag at `0x47C040`, vtable `0x47CB38`): `+0x0C` destroy `0x244298`, `+0x14` `0x2442C8` (its argument back, [sound.md](sound.md)), `+0x1C` `0x2442D0` (1). |
| `0x242C28` | — | read | A variadic print stub (arguments spilled, nothing done); then, uncalled, a lexicographic less-than of two byte ranges and a three-way compare of the same. |
| `0x242D30` | `list_free_nodes` | read | No caller: every node of a ring (head at `+0x04`) freed and the head linked to itself. |
| `0x242D90` | `game_static_init` | read | From `0x2477E8` (`.ctors`, 1) and `0x247808` (`.dtors`, 0), with 0xFFFF. Building: **56 four-float vectors at `0x4C8AA8`–`0x4C8E24` and the words gp+0x1F00…+0x1F70 (0, 0x101 … 0xD0D), gp+0x1EF8 −1: the same layout and constants as `streaming_static_init` ([streaming-2.md](streaming-2.md)), so a header's statics copied into each unit**; then **the game manager** at `0x4C8E28` (`ssx_game_manager_new`) and the default random state at `0x4C8F48` (`rand_default_state`). Destroying: the manager's three strings (`+0xC4`, `+0xC8`, `+0xCC`) released and its base destroyed (`0x316A50`). |
| `0x243710` | `gamemodule_delete` | read | The GameModule's destructor: the sixteen embedded states' vtables put back to the base (`0x47D138` at `+0xBC`, `+0xDC` … `+0x1F8`), the mode base's (`0x46D5B0`), freed on bit 0; then an inline mode destructor and two empty methods. |
| `0x2437C8` | `ssx_game_manager_delete` | read | The manager's strings released (`0x317F88`, `+0xCC`, `+0xC8`, `+0xC4`), the base destroy. Its range: the manager's getters `+0x78`–`+0x8C`, `+0xB0`[i], `+0xB8`[i], `+0xC0`, `&+0xC4`, `&+0xC8`, `+0xD0`, `+0x9C`, `+0xA4`, a constant 2, `+0xA0` got, and set with `+0x80` cleared. |
| `0x243918`, `0x243958`, `0x2439C0`, `0x243A28`, `0x243A58`, `0x243AD8` | `mode_base_delete`, `prestartscreen_delete`, `loadscreen_base_delete`, `startscreen_delete`, `gameloadscreen_delete`, `feload_delete` | read | The modes' deleting destructors (vtables `0x47D3D0`, `0x47D388`, `0x47D268`, `0x47D220`, `0x47D1D8`, `0x47D190`): the FE mode base's vtable `0x46D5B0` put back, freed on bit 0. `0x243918`'s range: the mode base's leaving flag set. |
| `0x243988` | `prestartscreen_load` | read | PreStartScreen's load (`+0x14`): nothing. Its range: InitLoadScreen's constructor (vtable `0x47D340`, `+0x04`, `+0x08` cleared) and a setter of `+0x04` = 1. |
| `0x2439F0`, `0x243A88`, `0x243B08` | `loadscreen_base_new`, `gameloadscreen_new`, `feload_new` | read | No callers (inline copies): `mode_base_new`, the vtable (`0x47D268`, `0x47D1D8`, `0x47D190`), `+0x0C` (and `+0x10`, `+0x14`) cleared; each with a getter of `+0x10`[i] after it. |
| `0x243BC8`, `0x243C30`, `0x243C60`, `0x243C90`, `0x243CF8`, `0x243D28`, `0x243D90`, `0x243DF8`, `0x243E28`, `0x243E98`, `0x243F00`, `0x243F38`, `0x243F68`, `0x243FD0`, `0x244038`, `0x2440A0` | — | read | The sixteen game states' deleting destructors (vtables `0x47D0E0` … `0x47CBB8`): the base's vtable `0x47D138` back at `+0x0C`, freed on bit 0; several ranges end with an inline constructor (`+0x00` cleared, the base then the state's own vtable at `+0x0C`), `0x243F00`'s with a setter of `+0x18`. |
| `0x244298` | `stream_pause_delete` | read | `GenericStreamPause`'s destructor (the base vtable `0x47D4A8`, freed). |
| `0x2442D0` | — | read | `GenericStreamPause` `+0x1C`: 1. |
| `0x2442D8`, `0x2442E0` | `inputsync_set_0`, `inputsync_set_4` | read | InputSync's `+0x00`, `+0x04` set (from `0x228318`, `0x237018`, `0x237158`, `0x26C180`). |
| `0x2442E8`, `0x244350`, `0x244380` | `vfxman_wrap_delete`, `vfxman_wrap_14`, `vfxman_wrap_1c` | read | The VisualEffectsMan's wrapper (vtable `0x47CAC0`): its object (`+0x10`, vtable at its `+0x44`) destroyed, then `managed_object_delete`; `+0x14` and `+0x1C` passed to the object's `+0x14`, `+0x1C`. `0x244380`'s range: the game-mode handler base's constructor (vtable `0x47CA58`). |
| `0x2443C8` | `gmhandler_base_delete` | read | The handler base's destructor. Its range: the store of the GameModeMan into gp−0x4A0 ([events.md](events.md)). |
| `0x244400` | — | read | The handler base's `+0x14`: nothing. |
| `0x244408`, `0x244410`, `0x244418`, `0x244420`, `0x244428`, `0x244430` | — | read | The handlers' default methods: 1; nothing; nothing; 0; nothing; nothing (in 3–10 handler vtables each). |
| `0x244438`, `0x244468`, `0x244498`, `0x2444C8`, `0x244508`, `0x244538`, `0x244568`, `0x244598`, `0x2445C8`, `0x2445F8` | — | read | The game-mode handlers' deleting destructors (the base vtable `0x47CA58` put back, freed). `0x2445F8`'s range: the card manager's getters (the device, the state, `+0xBC`, `+0xC0`). |
| `0x2444F8`, `0x244500` | — | read | Handler 9's `+0x54`, `+0x5C`: nothing. |
| `0x244648` | — | read | No caller: the card manager's inline methods: callback `+0x78` called; the flags tested (any, unless `+0x440`); any flag; the flags; `+0x440` = 1; flag bits 5–8 less 1. |
| `0x2446C8`, `0x2446E8` | `mc_set_title_w`, `mc_set_title_a` | read | No callers: a wide or ASCII title into `+0x276`. `0x2446E8`'s range: `&+0x276`; the five front-end flag setters `+0x11C`–`+0x12C`. |
| `0x244738`, `0x244740`, `0x244748`, `0x244750` | — | read | The manager's default callbacks: nothing, 0, 1, 0. |
| `0x244758` | — | read | `+0x40` of its argument cleared (from `gamestate_finish_enter`, `0x233B28`; gameflow.md's "empty online hook" is not empty). |
| `0x244760` | — | read | No caller: the views' prefetch (`gameviews_stream_prefetch`), then with no wait under way and the views not in, the wait started (`+0x9C`, `+0xA0`) and 0; else 1 ([loading.md](loading.md), *The race waits for the views*). |
| `0x2447B8`, `0x244820`, `0x244850` | — | read | The AIVisualEffectsMan wrapper (vtable `0x47C5B0`): as the VisualEffectsMan's, its object's vtable at `+0x04`. |
| `0x244880`, `0x2448D0`, `0x2448F0` | — | read | The SSXStatsMan wrapper (vtable `0x47C538`): its object freed, `managed_object_delete`; `+0x14` `0x2D1ED8`, `+0x1C` `0x2D1EE0` on it. |
| `0x244918` | — | read | No caller: `gamemodule_tick`'s step 3 (the streaming wait, [loading.md](loading.md)) as a function: 1 when the game may tick. |
| `0x244A20` | — | read | No caller: its step 4 (the overlays: the mission's events 8 and 9 opening overlays 0x1D and 0x1E, the debug overlay 0x22 from gp−0x1024, the pause on request, the debug menu's input while it is up). |
| `0x244D38` | — | read | No caller: its step 5 (the state step, the replay, the script engine, the object groups 1–6, the crowds and particles, the views and the triggers' views). |
| `0x244FF0`, `0x245018` | — | read | No callers: `gamecomm_tick` when gp−0x21C is set; `0x3F3E88` when gp−0x250 is set. |
| `0x245040` | — | read | No caller: `mode_base_tick`, leaving set; 1 when the game manager's `+0x04` is clear. |
| `0x245088` | — | read | No caller: every rider's interface `+0x9C` (the riders' manager `+0x78` count, `+0x28` list). |
| `0x245100`, `0x245310`, `0x245418`, `0x245638`, `0x245868`, `0x245A38` | `gameload_state_delete`, `gameload_outlodge_delete`, `gameload_conquer_delete`, `feload_hint_delete`, `feload_qpstat_delete`, `feload_inlodge_delete` | read | The loading screens' UI states' destructors (vtables `0x47C468`, `0x47C398`, `0x47C2C8`, `0x47C1F8`, `0x47C128`, `0x47C058`): the vtable put back, the state's base destroy (`0x39DEE0`). |
| `0x245128` | `gameload_state_setup` | read | Read in [gameflow.md](gameflow.md) (`102MPMatch` when the set-up's mode `0x535611` is 2, Multiplayer, else `99QPEvent`). |
| `0x2452A8` | `gameload_state_object_made` | read | **In Multiplayer (mode 2) `gameload_mp_object` (`0x245C40`), else `gameload_qp_object` (`0x245EB0`)**. |
| `0x245338`, `0x2453A8` | `gameload_outlodge_setup`, `gameload_outlodge_transition_in` | read | `118loadoutlodge` with its thread 0; the load's percentage (`%3d%%`, the game manager's `+0x38` truncated) into `%` (ported, `ssx3_hud::loading`). |
| `0x2453A0`, `0x2455C0`, `0x245860`, `0x245AC8` | — | read | Empty methods of four of those vtables. |
| `0x245660`, `0x2457F0` | `feload_hint_setup`, `feload_hint_transition_in` | read | Read in [gameflow.md](gameflow.md). |
| `0x245A60`, `0x245AD0` | `feload_inlodge_setup`, `feload_inlodge_transition_in` | read | `117loadinlodge` with thread 0; the percentage as above. |
| `0x245B88` | — | read | The race's ascending comparator of results (`0x536040`, unsigned; [events.md](events.md)). |
| `0x245C10` | — | read | A deleting destructor (vtable `0x47D4A8`, `GenericStreamPause`'s base). |
| `0x245C40` | `gameload_mp_object` | read | Multiplayer's load screen objects (`102MPMatch`): `Location Text` gets `%s-%S` of the peak's name (`kT_Peak1name`–`3name` by `newrace_current_peak` 0–2; nothing for another peak, so the text is emptied) and the event's (`0x144BF0`); by the kind (`0x535610`) the title object shown (`+0x4C` with 1): 0 and 4 `Title Multi Race`, 1 `…SS`, 2 `…BA`, 3 `…SP`, 5 and 6 `…BC`. |
| `0x245EB0` | `gameload_qp_object` | read | Read in [gameflow.md](gameflow.md). |
| `0x2466C0`, `0x246C88` | `gameload_mp_player`, `feload_mpstat_player` | read | Read in [multiplayer.md](multiplayer.md). |
| `0x2477E8`, `0x247808` | — | read | `game_static_init`'s callers from `.ctors`/`.dtors` (`0x43CA64`, `0x43CAF4`). |
| `0x247828` | `dbgmenu_render_toggles` | read | The `Render Toggles Menu` (from `dbgmenu_static_init`, unreachable: [network.md](network.md)): a label, a separator, then 47 items over the words gp+0x13E8…+0x14A0: `AI Frames per Render Frame` (0–60), `Display Render Stats`, `Reset Stats`, `Use Small Texture 0`/`1`, 26 `Disable …` toggles (patches, their reflection and shadows, sparkles, line, tri (0–3) and transform strips, meshes and their reflection, the emitters, sprites, 3D sprites, texture rects, player strips, shadows, the board trails, visibility rects, snowfall, the board wake, the sky box, character specular, AI visual effects, bounding boxes), `Use Reflection Vector for Sphere Map`, **`Disable HUD elements` (gp+0x1468, the word `-nohud` sets)**, `Test Tunnel`, `Particle Size Scale` (1–2000), `Test Surface Types`, `Software Based Dynamic Systems`, `Temp Int` (0–20), `PROG2 x`/`y`/`z`/`w` (−10–10), `Enable Build Info`, `Enable NIS Mem Usage Info`, `Enable Gameflow Info`, `Profile Individual Effects`, `Show Surface Types`. |

## What other docs have wrong

- gameflow.md, *The states read*: state **0xE's enter deletes the slot's old save** (device `+0x54`, `memcard_delete_slot`), it doesn't make the directory; 0xD goes to 0xE when the slot holds a save or a broken one (not "a sound file"). **0xF's enter makes the directory and the icon** (`memcard_make_save_dir_wide`) after naming it. **0x1F's enter reads the slot's line** (`memcard_slot_text`, the title or "empty"…) into `+0x234`, not the file: the read is started by the front end (`mc_read_slot`, `0x23C900`, device `+0xEC`).
- gameflow.md's table: `0x23D448` is the tick mode's setter (13 callers), not a reset; `0x23C648` appears twice (once read, once skimmed); `0x244758` is not empty.
- gameflow.md's `+0xB4` "2" at construction is the settings kind; the manager's `+0xEC` is the kind's slot count (4, 6, 1).
- [multiplayer.md](multiplayer.md) and `ssx3_hud::loading::LoadScreen::mp_match`'s comment: **`102MPMatch`'s objects do get text in Multiplayer**, from `gameload_mp_object` (`0x245C40`), not `0x245EB0`: the location line and the kind's title.
- worldpainter-2.md lists device slots `+0x1BC`, `+0x19C`, `+0x1AC`, `+0x1DC` as outside its range; they are the base's current-port wrappers: `+0x1BC` the current port formatted, `+0x1AC` its card usable, `+0x18C` not a PS2 card, `+0x19C` and `+0x1DC` always 0, `+0x1D4` always 1, `+0x1FC` its card changed, `+0x22C` the port count (2), `+0x224` the slot count (6).

- **Rows this doc supersedes**: gameflow.md's skimmed and partly-read rows from `0x23C1B0` to `0x247828` (`0x23C1B0`, `0x23C648`'s second row, `0x23C728`–`0x23C7A8`, `0x23C900`–`0x23CB30`, `0x23CE10`, `0x23D448`–`0x23D4C0`, `0x23D538`, `0x23D6B0`, `0x23E140`–`0x240E28`, `0x240E88`–`0x241118`, `0x241258`–`0x241598`, `0x241800`–`0x2418C8`, `0x241998`–`0x241BB0`, `0x241E88`–`0x241FA0`, `0x2423A0`, `0x2423D8`, `0x242BE8`–`0x242D90`, `0x243710`–`0x2440A0`, `0x244298`–`0x245088`, `0x245100`–`0x245AD0`, `0x245B40`–`0x245C10`, `0x245C40`–`0x246C88`, `0x2477E8`–`0x247828`): `code-map` takes the first file's row for an address, and gameflow.md sorts first, so those rows keep the old status until they go.

## For the port

- **`ssx3_hud::loading::mp_match`** fills `Location Text` and shows the `Title Multi …` object by the kind (`gameload_mp_object`, above; ported 2026-10-12, `loading::mp_object`).
- **`ssx3_hud::memcard` / `ssx3-save`**: the port's card is a file, so the device's timings and errors don't arise; what the player meets that the port should keep: a save into an occupied slot asks to overwrite (state 9); a save whose title is already in another slot asks (0x37); an old save is deleted before the new one is written; a load checks the data (callback `+0x20`, the checksum) and marks a bad slot; the busy messages hold about 60 ticks after the device is done (0x11, 0x12, 0x20–0x22: waits of 60), the format 120. **Only memory card slot 1 is used** (the port count capped at 1; ported 2026-10-12, `ssx3_hud::memcard::PORTS`). The same-title question (0x37: its callback `+0xA0` is `0x1D7CB0`, step 23, `kT_FENameAlreadyExists`, Continue, then cancelled) arises: the title it compares (`+0x276`) is written by `fe_profileload_event` (`0x18FDC8`, the keyboard's Enter: the name given, `wstr_from_ascii` into the manager's `+0x276`; corrected 2026-10-12, `mc_set_title_w`/`_a` having no callers). **Ported 2026-10-12** (`ssx3_hud::memcard::Manager`): the states a good card reaches, with their waits (a save: the light tick, 3, state 6's 60 ticks from `mc_begin_search`'s wait, 7, 9 or 0xD–0x10, then 60 ticks of 0x11–0x12; a load 0x1F–0x23; a delete 0x18–0x1B with 60 ticks of 0x1A), the port scan every 5 ticks that makes `mc_ready` and `mc_load_check` skip a tick, and the base's callbacks, answers and events as decompiled (`fe_memcard_update`, `fe_memcard_answer`, `fe_devselect_event`, `fe_profileload_event`, `fe_profileload_save`, `ov_savereplay_event`, `ov_saverecords_event` `0x1FF3F8`: the replay's with kind 2). The overwrite question (9) is the port's step 1. The free and total lines (`%d Free`, `%d Total`) are not localised.
- `Disable HUD elements` (gp+0x1468) is the `-nohud` word; nothing else in a race sets it.

**The device under it, ported 2026-10-14** (`ssx3_hud::memcard::Device`, from `memcard_enter` `0x2C45E8` and `memcard_poll` `0x2C5300`, decompiled again): a state whose call syncs (the poll's first list: 2, 6, 8–0xF, 0x12, 0x16–0x18, 0x1C–0x1E, 0x23–0x27, 0x29–0x2B, 0x2D–0x2F, 0x31–0x33, 0x36–0x3B and the raw file states) waits for `sceMcSync(1)` and goes on by its second switch; a state with no call of its own entered (0, 5, 0x13, 0x14 among those the manager starts) asks `getinfo` unless one is in flight, 3 always; the poll takes a finished `getinfo` in first, and at its end any state that went to the port checks returns to 0 (another `getinfo`). So with every call through by the next poll: a port select takes two polls (3 → 0 with `getinfo` → idle), a scan of N saves 2 + 5N + 1 (4 with none: 5, 6, 7, then the `getinfo`), a delete six, the directory and icon ten, a write three to 0x34 (held: `memcard_write_done`), its close two, a read three to 0x35 (`memcard_read_done`), its close two. The manager's full tick polls the device first (`mcman_tick_states` `0x23D6B0`: then the slot answers, the port watch, a pending scan taken only with the device idle, the 5-tick port scan only with it idle, selecting the port through the device), the light tick (`mcman_tick_light` `0x23D538`) likewise, holding a pending scan while the device is busy and going back to the full tick only once it is idle.

## Left

Nothing in the range is left skimmed. Not followed: what the front end's callbacks answer in each card state (its card states, [frontend-online.md](frontend-online.md)), and who reads the 56 vectors at `0x4C8AA8`.
