# The HUD, the in-race screens and the UI framework

What the player sees on screen during a race, and the framework under it (PLAN.md Phase A, first pass, 2026-10-06). Areas: the UI framework (`ui`, `0x394000`–`0x3A4000`), the in-race overlays and the HUD (`0x1E0000`–`0x200000` of `ui-screens`, and `ui-screens2`). Read: the engine, the state machine and its stack, the `.LUI` file's layout, screens, elements, threads and animations; the HUD's setup, update, messages and the outline of its draw (each element's condition, layout record and text); the overlay factory, the pause menus and their actions, the yes/no dialogs, the post-race chain and the finish screen. Not read yet: most element types' draw code, the text element's formatting, list boxes, most results screens' contents, the message center. The front end's states (`cFEState…`) are left for their own round; the overlays reuse the same framework.

## The UI engine (`UIEngine`)

Built by the GameModule's load (`0x22EBB8`, at `0x22F3C8`): 0x70 bytes (`ui_engine_new`, `0x397658`), kept at **GameModule+0x48**; loaded from `data/ui/ov` (`ui_engine_load`, `0x397790`: `data/ui/ov.lui`, then `OV_1.SSH`). The front end has its own engine on `FE.LUI` (`0x232A60`, `0x232CF8`, `0x233310`).

| Field | |
|---|---|
| `+0x04` | the `.LUI` file, loaded whole (`0x3E1418`) |
| `+0x08` | the fonts (the game manager's `+0x88`; below) |
| `+0x0C` | the input object (`OVUIInput`, 0x1C bytes, vtable `0x46CE10`): `+0x164` select a pad, `+0x16C` pad present, `+0x144`/`+0x14C` button tests, `+0x174` poll |
| `+0x10` | the localised strings (the game manager's `+0x8C`; vtable at `+0x04`, `+0x24` looks a key's hash up, 0 if none) |
| `+0x14` | the UI sounds (`OVUISound`, 8 bytes, `0x1A2F70`): `+0x14` plays a sound id (4 refused, 6 accepted) |
| `+0x18` | **the stack**: a list of states (below); `+0x34` the resident states (the HUD) |
| `+0x50` | the anim section of the `.LUI` (`ui_anims_set`, `0x396C88`) |
| `+0x58` | the texture table (`ui_textures_load`, below) |

**Each tick** (`ui_engine_tick`, `0x397B88`, from the GameModule's tick at three places, below): the input object's poll, then `uistack_tick` (`0x39EC50`): the stack's state machine (`uistack_step`, run a second time when a state closed), then every active resident state's update (`+0x64`) and its screens' tick.

**The draw** (`ui_engine_draw`, `0x397948`, from the GameModule's draw at `0x22BFB8`): a render state pushed (the default `0x500E20`), the 2D mode, an orthographic view **0, 0 to 640 × 480** (depth −1 to 1), Z writes off and ZTST always, ATST always, AREF 0x14, ALPHA_1 mode 5 ((Cs − Cd)·As + Cd, plain alpha blending), both clamps (`render.md`, the render state); then `uistack_draw` (`0x39E730`): **the stack's states first, then the residents**, each drawn (`+0x7C`) when its flag bit 3 is set.

## The `.LUI` file

`OV.LUI` (426,648 bytes) holds every in-race screen; `FE.LUI`, `FL.LUI`, `GL.LUI`, `SU.LUI` the others. Each has its textures in `<name>_1.SSH`. Little-endian; offsets from the file's start unless said.

| Offset | Header |
|---|---|
| `+0x00` | `IYF\0` |
| `+0x04` | float 3.9 (a version) |
| `+0x08` | the anim section (OV: `0x18`) |
| `+0x0C` | the screen table |
| `+0x10` | the texture table |
| `+0x14` | the font table |

**Names are hashed** (`name_hash`, `0x317398`/`0x317340`): h = (h << 4) + c over the bytes (signed); g = h & 0xF0000000; when g ≠ 0, h ^= g >> 23 and h ^= g. (A PJW hash with 23 where the classic has 24: `fefont` → `0x06CBD654`, `hud` → `0x6FB4`.) Screens, objects, threads, textures, fonts and string keys are all found by this hash.

- **Screens:** a count, then (hash, offset) pairs; the offset is from the screen table's start. OV has 38: `109MultiplayerStandings`, `112messagecenter`, `113ViewMessage`, `119Save Replay`, `121Profilesave_pda`, `122Autosave`, `142audio_pda`, `143radio_pda`, `265InGameError`, `282ReadPrivateMessage`, `31paus_freeride`, `37beoptions`, `38session`, `40race_pre`, `41freestyle_pre`, `42freestyle_standings`, `43final_standings`, `50multifs_pre`, `61toptimes`, `62reward_list`, `63bc_start`, `68rival_pre`, `70peakchal_results`, `87yndialog`, `90bc_fail`, `98enterlodge`, `Fullkeyboard`, `Map`, `OV_darkblue` (the shared backdrop of the results screens), `PDATemplate`, `bganim1`, `finishov`, `hud`, `popup`, `64replay` and three names not found among the executable's strings (`0x2CE8DC1`, `0x6EBFA84`, `0x153C24D`).
- **Screen data** is RefPack-compressed when it starts `10 FB` (all of OV's are: `ui_screen_set_data`, `0x39C1D8`, unpacks it into a block tagged `UIScreenData`). Unpacked: `+0x00` the screen's hash, `+0x04` the objects' offset, `+0x08` the threads' offset (below).
- **Textures:** a count (OV: 150), then 24-byte records: `+0x00` the image's hash, `+0x04` byte 1 the image index in the `.SSH`, `+0x08`–`+0x14` four floats, the UV rectangle. `ui_textures_load` (`0x397C88`) uploads every image of the `.SSH` (`UITPage`, the graphics manager's `+0x174`) and builds 32-byte records (`UITextureELs`): `+0x00` the page, `+0x04`/`+0x08` 1.0, `+0x0C` the record's second float, `+0x10` the first, `+0x14`, `+0x18` the third and fourth, `+0x1C` the hash. `ui_texture_find` (`0x397ED0`) returns a record by hash; `0x397F08` its page.
- **Fonts:** a count, then (hash, length, name): OV names `fefont` and `hudfont` (the files in `DATA/FONTS`). The font manager (the game manager's `+0x88`) holds up to four (`+0x34` the count, 12 bytes each: hash, name, font); `ui_fonts_from_lui` (`0x398038`) reads the table, `ui_fonts_load` (`0x3980B8`) loads each (`UI Font`, 0x84 bytes, `0x391138`), `ui_font_find` (`0x397F40`) finds one by hash.
- **Anims:** a count (OV: 353), then records: `+0x02` u16 the frame count, `+0x04` the channel count, `+0x08` the anim's id, `+0x0C` the record's size, `+0x10` the channels. A channel: `+0x00` u16 0x51, `+0x02` u16 the channel id, `+0x04` u16 its size, `+0x06` u16 the key count, `+0x0A` s16 the first value, then (u16 frames, s16 value) per key; the value is interpolated linearly across each key's frames (`ui_anim_channel_value`, `0x396D18`).

**Objects** (in a screen's data, at its objects offset): a count, then records, each `+0x00` u16 the type, `+0x02` u16 the record's size, `+0x04` the object's hash, `+0x08` a flags word (bits 0–4 → the element's flags 8–12, bit 6 visible, bit 7, bit 9 enabled), `+0x0C`… per type (`ui_element_load`, `0x39F950`, keeps a pointer to `+0x0C`). By type (`ui_object_new`, `0x39CBC8`; each tag is its allocation tag):

| Type | Tag | Size | Its record |
|---|---|---|---|
| 0x10 | `cUIGroup` | 0x90 | `+0x20` a count, `+0x24` the children's hashes: they move under the group |
| 0x11 | `UIIcon` | 0x88 | `+0x20` flags (2 bits, the fit), `+0x24` the texture's hash, `+0x28`/`+0x2A` u16 width and height in hundredths of a pixel (`ui_icon_load`, `0x3984E8`) |
| 0x12 | `UIListBox` | 0x31C | (`0x3992B8`, not read) |
| 0x13 | `UIMenu` | 0xA8 | `+0x20` a byte count, `+0x24` the items' hashes; `+0x95` the selected item |
| 0x15 | `UIPair` | 0x80 | two children's hashes at `+0x20`, `+0x24` |
| 0x16 | `cUISlider` | 0x90 | two children at `+0x24`, `+0x28` |
| 0x17 | `UIText` | 0xBC | `+0x20` 2 bits, the alignment; `+0x22` bit 0; `+0x24` the string key's hash; `+0x28`–`+0x2B` a colour, bytes / 255 (`ui_text_load`, `0x39FF40`) |
| 0x18 | `UIVector` | 0x90 | (`0x3A2DD0`, not read) |
| 0x19 | `cUIProgress` | 0x88 | two children at `+0x20`, `+0x24` |
| 0x20 | `cUITextScroll` | 0xD0 | `+0x22` a byte count, `+0x2C` children |
| 0x21 | `cUIScroll` | 0xCC | two children at `+0x20`, `+0x24` |

**Threads** (the named sequences that drive a screen: `TransitionOut`, `trans_out`, `showhelp`, …): a count, then frame records: `+0x00` a label's hash (0 when unnamed), `+0x04` the record's size, `+0x08` u16 the frame, `+0x0A` u16 the command count, `+0x0C` commands (u8 opcode, u16 size at `+0x02`). The commands (`ui_thread_step`, `0x39C4C8`, at the frame the thread reaches):

| Opcode | Does |
|---|---|
| 0x10 | stop the thread |
| 0x11 | go to the frame labelled `+0x04` (a loop) |
| 0x12 | start the thread labelled `+0x04` alongside |
| 0x20 | play anim `+0x04` on object `+0x08`, mode `+0x0C` (`0x39F818`) |
| 0x21 | a command to object `+0x04` (its vtable `+0x6C`, with `+0x08` and the data at `+0x0C`) |
| 0x30 | an event named `+0x04` to the owning state (its `+0x84`), else to the engine's handler |
| 0x41 | stop; the owning state closes (phase 7) |
| 0x42 | the owning state starts running (phase 3) |
| 0x43 | the screen's root resets; the owning state starts closing (phase 6) |
| 0x22, 0x31, 0x40 | nothing |

## States and the stack

Every screen-owning object, front end and overlays alike, is a **state** (`uistate_new`, `0x39DDF0`, 212 callers; vtable `0x494038`):

| Field | |
|---|---|
| `+0x00`, `+0x04` | list links |
| `+0x08` | the vtable |
| `+0x0C` | its id (a hash; `uistack_find`, `0x39F528`, finds a state by it on the stack, then among the residents) |
| `+0x10` | the UI engine |
| `+0x14` | the pad being polled (0xFF none); `+0x15` the pads it listens to (0xF) |
| `+0x1C` | **the state word**: bit 0 a child of `+0x20`; bits 1–2 its open children; bit 3 drawn; bit 4 entering again; bit 5 active; bit 6 resident; bit 7 destroy when closed; **bits 8–13 the phase**; bit 14 |
| `+0x20` | the parent |
| `+0x24` | its screens (a list) |
| `+0x40`, `+0x44` | |

Its vtable: `+0x0C` destroy, `+0x24` setup, `+0x2C` exit, `+0x34` start, `+0x3C` the transition in (returns done), `+0x44` an input event, `+0x4C` after input, `+0x54` the transition out (returns done), `+0x5C` end, `+0x64` **update**, `+0x74` before drawing, `+0x7C` **draw**, `+0x84` an event by name, `+0x8C` a child's news (0x15 opened, 0x16 closed), `+0x94` an object made, `+0x9C`, `+0xA4` (overlays: element events, below), `+0xC4` a message, `+0xCC` may pause.

**The phases** (`uistack_step`, `0x39E800`, for each active state on the stack): 1 waiting; 2 setup (`+0x24`), then 4 at once; 4 entering (`+0x3C` until done → 3); 3 start (`+0x34`) → 5; **5 running** (`+0x64` each tick, then its screens' tick); 6 leaving (`+0x54` until done → 7); 7 closing (`+0x5C`, `+0x2C`; inactive; destroyed if bit 7; a child tells its parent, which becomes active again when it has no open children) → 8. The `.LUI` threads move states between phases (commands 0x41–0x43), so a screen's own animation decides when it has finished coming in or going out.

**The stack** (`UIEngine+0x18`): `uistack_push` (`0x39EE70`, what `ov_open` uses) puts a state on top; with the stack empty it starts in phase 2, else a running top goes straight to phase 7 (closing, destroyed if asked) and the new one waits. `uistack_push_child` (`0x39EDE0`) opens a child over its parent; `uistack_push_replace` (`0x39EF50`); `uistack_close_top` (`0x39ECE0`, n states to phase 6, destroyed); `uistack_add_resident` (`0x39ED88`: bits 5 and 6, its setup at once, onto the resident list).

**Input** (`uistate_input`, `0x39E060`, the base update): for each of two pads the state listens to, when present, a button (`+0x14C`, or `+0x144` on the first pad only) goes to the state's `+0x44`; if it doesn't take it, to each of its elements that take input (element flag bit 0, vtable `+0x24`), and finally `+0x4C`. The overlays' update (`ov_update`, `0x20E948`) first runs `gamemodule_pause_wanted(…, 1)` (below), then this.

## Screens and elements

A screen (`UIScreen`, 0xD4 bytes, vtable `0x493FE0`; `ui_screen_load`, `0x397810(engine, owner, screen hash, reuse)`): `+0x0C` its unpacked data, `+0x10` its data, `+0x14` flags, `+0x18` its threads, `+0x34` the threads section, `+0x38` the objects section, `+0x3C` its objects by index, `+0x40` the root element (a group), `+0xB4` its objects (a list), `+0xD0` the owning state. It is created with its objects (`ui_screen_create_objects`, `0x39CA20`) and attached to the state; `ui_screen_find_object` (`0x39D3B0`, 988 callers) finds an object by hash; `uistate_hide_object` (`0x39E408`) and `0x39E498` hide or show one by name across a state's screens.

**Threads at run time** (`UIThread`, 0x14 bytes; `ui_screen_play_thread`, `0x39C3C0(screen, index, alongside)`, 200 callers; `ui_screen_find_thread`, `0x39C2C8`, by label): `+0x0C` the frame, `+0x0E` the frame last run, `+0x10` an end frame (0xFFFF none), `+0x12` the step (1 or −1); unless alongside, the playing thread is stopped. Each tick (`ui_screen_tick`, `0x39D2C8`) a thread runs the frame it is on and moves one frame (**one frame a tick, 60 a second**); a stopped thread is destroyed. The screen's root is told the current thread (`0x398460`).

**Elements** (`ui_element_new`, `0x39F680`; base vtable `0x494548`):

| Field | |
|---|---|
| `+0x14` | flags (0x1204B at first): bit 0 takes input, bits 8–12 from the record, bits 13–18 a channel value |
| `+0x18` | a value for the owner (the pause menu stores each item's option here) |
| `+0x1C`–`+0x28` | a colour |
| `+0x2C`–`+0x34` | three angles |
| `+0x38` | its hash; `+0x3C` its record's data; `+0x40` its parent |
| `+0x44`, `+0x48` | its position |
| `+0x50`, `+0x54` | its scale |
| `+0x5C` | its screen |
| `+0x60`, `+0x64` | |

**Animation channels** (`ui_element_set_channel`, `0x39FB98`, the element's `+0x64`): 0 x, 1 y; 3, 4, 5 the angles (degrees × 0.017444); 6, 7 → `+0x60`, `+0x64`; 9, 10 the scale (per cent); 12 flag bits 13–18; 13–16 the colour (/ 255). Element types handle higher ids themselves (OV's first anim drives ids up to 119). **Playback** (`UIAnim`, 0x14 bytes, `ui_anim_new_by_id` `0x396C90`; `ui_anim_advance` `0x397000`, `ui_anim_apply` `0x397130`): mode 0 follows the thread's frame (from the frame it started on), 1 forward, 2 backward, 3 back and forth; bit 3 loops modes 1 and 2, else they hold the last frame. Values are integers in the file (pixels, per cent, degrees, 0–255).

**Text** (`UIText`, vtable `0x493EF8`): `ui_text_set_id` (`0x3A0B50`) sets a string key's hash (`+0xB0`) and refreshes; `ui_text_set_raw` (`0x3A07A0`) sets the text itself. The pause menu shows how a label is chosen: the key's localised string when the strings object has it, else the key itself (`0x1F81B0`).

## The HUD (`cOVStateHUD1P`)

A resident state (0xC98 bytes, `hud_new` `0x1E9A78`, vtable `0x473DA0`, id hash `hud`), built by the GameModule's load with its phase set to 5 and added as a resident (`uistack_add_resident`), so it updates every tick and draws over the stack. Its own methods: `+0x0C` destroy `0x21CC88`, `+0x24` **setup** `hud_setup` (`0x1E9B18`), `+0x64` **update** `hud_update` (`0x1EA978`), `+0x7C` **draw** `hud_draw` (`0x1EC440`), `+0xC4` **messages** `hud_message` (`0x1EC238`). It draws everything itself from **static layout records** in the executable, not from the `.LUI`'s `hud` screen.

| Field | |
|---|---|
| `+0x48`, `+0xD4` | the two **views** (one per human player; below) |
| `+0x160`–`+0x168` | the mail icon's flash: on, pulse (cycle 1 s), time (to 5 s) |
| `+0x16C`–`+0x178` | the clock's metrics: separator width, digit-pair width, sign width, the shift for a narrow `1` |
| `+0x17C`–`+0x188` | the clock: hours, minutes, seconds, hundredths |
| `+0x18C` | the challenge's id |
| `+0x190`–`+0x198` | the song box: time, box alpha, text alpha |
| `+0x19C` | the song box's lines (0x68 bytes each: text, width, height); `+0x3A4` the count, `+0x3A8` the title's last line, `+0x3AC`/`+0x3B0` the box's size, `+0x3B4` the song's hash |
| `+0x3C0`, `+0x3C4`, `+0x3C8` | **the big message**: progress, id (0x50 none, 8 GO, 0x3A mission success), its string key |
| `+0x3CC` | **the HUD flags** (below) |
| `+0x3D0` | the low-time blink |
| `+0x3D4`, `+0x3D8` | hidden (messages 0/1); the hide count (messages 3/4) |
| `+0x3DC` | three record rows (0x18 bytes: text, rider's character, width); `+0x424` the widest |
| `+0x428`, `+0x42C` | the fonts `fefont`, `hudfont` |
| `+0x430` | the clock's separator string (by the language bits 22–24 of the options word `0x535010`) |
| `+0x434`–`+0x470` | textures by name: `go`, `nm1w`–`nm3w` (the countdown), `nm1w`–`nm6w` (places), `st_w`, `nd_w`, `rd_w`, `th_w`, `slash`, `switch` |
| `+0x474` | the panel texture (the graphics manager's `+0xF50`) and its size |
| `+0x494` | 26 texture records (below) |
| `+0x4FC` | five meter piece sets of three (top, stacker, bottom) |
| `+0x53C`–`+0x558` | the meters' piece counts and scales, per layout (from the layout records 4, 84, 54, 134) |
| `+0x55C`, `+0x560` | the uber-trick hint (which of two) and its glyph text; `+0x6AC`, `+0x7F8` "RECOVER = @square"; `+0xB48` "Press X to skip" |
| `+0x944`, `+0xA48` | two message texts (UTF-16, messages 12 and 14), `+0xA44` the first's timer |
| `+0xC94` | a blink, while a recorded input plays (`0x279008`) |

**The views** (0x8C bytes each, at `+0x48`): `+0x00` the rider's index among the race's riders (`race+0x28`; −1 none), `+0x04` the player's index (`race+0x40`), `+0x08` a widget (`0x20EAE8`; its rectangle from layout 52, or 132 mirrored for the second view, `0x20EB98`), `+0x44` the last race position, `+0x48` its change flash, `+0x4C` a pulse, `+0x54`–`+0x60` a colour, `+0x64`, `+0x68`, `+0x70` pulses for trick messages 9, 10, 1, `+0x6C` message 1's value, `+0x74` goal reached, `+0x78` its flash, `+0x7C` bonus points, `+0x80` HUD flags to clear and `+0x84` to set for this view, `+0x88` **what replaces the HUD** for this rider (1 finished, 2 time up, 3–6 the messages 0x31, 0x33, 0x32, 0x2C).

**Its textures** (`+0x494`, by the name hashed in the module's static constructor `0x212830`; index 0 not resolved): 1 `knkd`, 2 `timeup`, 3 `ptstar`, 4 `mail_icon`, 5 `collectibles_icon`, 6 `ckpt`, 7 `tmbo`, 8 `fini`, 9 `cc_bg`, 10–13 `cc_25`, `cc_50`, `cc_75`, `cc_100`, 14 `bigc`, 15 `bigcCIRC`, 16 `Wipeout Bar Cap`, 17 `Wipeout Bar Mid`, 18–19 `square NML`, 20–22 `chyronleft`, `chyron`, `chyronright`, 23 `stylebonus`, 24 `monster trick`, 25 `Off Limits`. **The meter pieces** (`+0x4FC`, sets 0–4): Empty Coil, Empty Stem BG, White Coil, White Stem BG, White Stem Fill, each Top, Mid Stacker, Bottom. **Button glyphs** (`0x4C8380`, 36-byte entries: name hash, texture hash, page, width, height, UVs): `@x`, `@square`, `@circle` and others, drawn inline in text.

### Layout records

**169 records of 0x24 bytes at `0x4764F0`** (to `0x477CB4`): records 0–79 are the one-player layout, 80–159 the same elements for split screen, 160–168 more for split screen only. The draw picks the table by the number of views (GameModule `+0x84`'s `+0x10` = 1: `0x4764F0`, else `0x477030`) and addresses an element by its index.

| Offset | |
|---|---|
| `+0x00`, `+0x02` | i16 x, y (640 × 480) |
| `+0x04`, `+0x06` | i16 width, height (−1: the drawn thing's own) |
| `+0x08`, `+0x0C` | float scale x, y |
| `+0x10`–`+0x1C` | float colour **A, R, G, B** (0–1; vertices take them × 128) |
| `+0x20`, `+0x21` | i8 alignment x, y: −1 left/top, 0 centre, 1 right/bottom (`hud_align_x` `0x21E798`, `hud_align_y` `0x21E7F0`) |
| `+0x22` | the render layer (state word 2 bits 5–9) |

The second view mirrors x (640 − x, alignment flipped unless told not to). The indices met in the draw, with the one-player record:

| Index | Record (x, y, size, scale, ARGB, align) | Shows |
|---|---|---|
| 0, 70 | 270,164 / 370,164; 0.6 | texts with flag 0x4000000, one view (70: message 14) |
| 2 | 320,80; 0.9; bottom | combo results (messages 38, 48) |
| 4, 6, 7 | 582,392, 50 × 242 (7: 4 × 242); bottom | the coil meters (6 green at 70 %, 7 red) |
| 8 | 320,120, 164 × 64; top | GO |
| 9–11 | | the countdown's 1, 2, 3 |
| 13, 14 | 320,65 / 320,150; 0.7 | the combo (message 3), "+points" (message 2) |
| 17 | 620,20; 1.3; right, top | the score |
| 18 | 320,100; 1.2 | message 1, and messages 46–47 |
| 21 | 320,100; 1.2 | messages 35–36 |
| 23 | 20,20; top left | the records board, "GOAL: %d" |
| 26 | 320,20; top | the clock |
| 27, 66 | 320,180, 240 × 41 / 320,190 | time up / finished |
| 28 | 320,110 | the multiplier (message 4) |
| 29 | 320,450, 360 wide; 0.7; yellow; bottom | the trick name (message 0) |
| 48, 50 | 20,100 / 20,132; 0.7 | challenge goal, count, height |
| 52 | 60,230, 80 × 240; red | the views' widget rectangle (`0x476C40`) |
| 53 | 320,435; 0.8 | RECOVERED! (message 33) |
| 54 | 320,448, 154 × 12 | a horizontal bar of 23 and 18 px pieces (its piece scale set up from this record, `0x476C88`) |
| 56 | 620,20; 1.3; right, top | message 25 |
| 58, 59 | 320,140 | MISSION SUCCESS and the mission's line |
| 61 | 40,400, 50 × 32 | the mail icon |
| 62, 63 | 320,450 / 320,270, 360 wide; 0.7 | message texts 12 and 14 (with a panel behind) |
| 67, 68, 71 | | online: waiting, resuming, time left |
| 74, 75 | 20,65 / 20,78; 0.7 | "OPPONENT" and the gap |

### The HUD flags (`+0x3CC`)

Rebuilt each tick from a word per event type (`0x477CB8`, by `0x535612`): race, rival time and rival points `0x1530C047`, slope style `0x1530C056`, half pipe and big air `0x1530C016`, the peak challenges `0x1530C006`, free ride and mission `0x1530C380`; bits 16–18 (song box, messages) carry over. The bits read so far:

| Bit | |
|---|---|
| 0x1 | race positions (set with more than one rider) |
| 0x2 | the score |
| 0x4, 0x8 | the clock; with hundredths (challenges) |
| 0x10 | the records board (three best scores) |
| 0x20 | "GOAL: %d" (with the mode object's `+0x8C`) |
| 0x80, 0x100, 0x200 | free ride's (not followed) |
| 0x400, 0x800, 0x1000, 0x2000 | a challenge's score and "Goal: %d", "Count: %d / %d", "Height: %d.%02dm", the trick it asks for |
| 0x4000 | trick names (cleared for a view while messages 0xB or 0x21 show) |
| 0x10000, 0x20000, 0x40000 | the song box, message texts 1 and 2 |
| 0x80000 | the mail icon flashing |
| 0x100000 | the finish displays and trick-message icons |
| 0x200000 | the coil meters |
| 0x400000 | a challenge is running |
| 0x1000000, 0x4000000, 0x10000000 | not followed (0x10000000 draws `switch` and the percent and count widgets) |
| 0x8000000 | versus: the opponent's score (two riders, not Multiplayer offline, not a race or time challenge) |

**The HUD option** (bits 30–31 of the options word `0x535010`, the options overlay's `kT_CMNHUDFull`/`kT_CMNHUDMinimal`): 1 makes the update clear `0x07104040` (and 0x8000 unless 0x2000 is set); 2 makes the draw skip each view's trick messages and widgets, the clock and the mail icon (the finish displays, the big messages and the countdown stay). **Once the race is over** (`race_over`) only the song box and the message texts stay.

### The update (`hud_update`, each tick, also paused)

1. The flags (above). With the race object's first word 6 the records and goal go; with 5 the positions stay; other values clear the positions. Outside free ride a clock is wanted.
2. Paused (game state bit 0): stop here.
3. **The song box** (when a song starts, message 5): the lines "EA RADIO BIG" (hudfont, scale 0.75 of layout `0x476D60`), the title wrapped to 300 px, the artist, the album; the box is the widest line + 40 by the lines' heights + 28. Over 8 s: the box fades in over 0–0.4 s, the text 0.4–0.8 s, both hold to 7.2 s, the text fades out to 7.6 s, the box to 8 s.
4. The records board (flag 0x10): the player's score (`trick+0x198`, plus a bonus in points modes) against the event's three records (`0x536040` by `0x536108`); a row the player beats shows the player's character instead.
5. **A challenge** (script manager `[gp+0xD00]` `+0x2A0` ≠ −1 and running): its id, its flags (`+0x04` score, `+0x10` count, `+0x28` height, `+0x34` trick), and its clock.
6. The big message's progress (1 s), message text 1's timer (5 s).
7. **The clock**: the race's elapsed ticks (`race+0x0C`); with a time limit (the mode object's `+0x88`, unless bit 9 of `0x5302D0`) it counts down from the limit (`+0x78`, in ticks, rounded to seconds); a challenge's clock is its own (`+0x20`, counting down when `+0x24` is negative). Kept as hours, minutes, seconds (and hundredths with flag 8); counting down without hundredths rounds the seconds up. **Low time:** counting down with 10 s or less, `+0x3D0` blinks (a 1 s cycle); at zero it holds at 0.5.
8. The mail flash (5 s).
9. **Per view:** a finished rider (finish timer `Rider+0x470` ≥ 0, outside free ride) gets its finish display (2 when `Rider+0x480`, time up; else 1) and the rest of the HUD off. Otherwise the trick messages set per-view state: the position change flash (`Rider+0xEC`), the colour of message 9 by its value (four colours from `0x4C7E28`), the uber hint swapping between L1 and R1 each time message 9 ends, the pulses of messages 1, 9, 10, and the big message from messages 26 (GO) and 27 (mission success, with its string key); goal reached when the score passes the mode object's `+0x7C`.

### The draw (`hud_draw`, partly read)

Too large for the decompiler (19.7 KB); read from the disassembly by sections. Nothing is drawn while `gp+0x1468` is set. In order:
1. Message texts 1 and 2 (flags 0x20000, 0x40000) on panels, layouts 62 and 63.
2. The song box (`0x2204E8`), unless the hide count is up; the replay blink (`0x220B18`) while `+0xC94` ≥ 0.
3. **Stop here** if hidden (`+0x3D4`), the hide count is up, or the race's start sequence is on (GameModule `+0x28`'s first word 1–9).
4. **Per view:** the finish display (`hud_draw_finished`, `0x21F6A8`: `fini` at layout 66 with the finish time, or the score in points events, below it; `timeup` at layout 27). A "pop" scale when trick message 24 runs: 1 + 0.2·sin(4πp)·(1 − p²). Then, unless minimal, **each trick message slot** of the rider (below), by id. Then the coil meters and their panels (flag 0x200000: `hud_draw_stack_meter` and `hud_draw_panel`), the switch icon and the percent and count widgets (flag 0x10000000), the challenge texts (flags 0x400–0x2000).
5. **The big message:** GO (`go`, layout 8) or MISSION SUCCESS (layout 58, the mission's string at 59), scaled and faded by its progress with the same constants as the countdown (0.6, 0.4, 1.667). With none, **the countdown**: while the race object's `+0x1C` (ticks to the start) is positive, the digit n = ceil(ticks / 60) (`nm1w`–`nm3w`) at layout 8 + n. With f the part of its second still to run (1 down to 0), the digit's size is 0.4 + 0.6·f (it shrinks across the second) and its alpha 1 − (f − 0.6)·1.667 while f > 0.6 (rising from 1/3), 1, then 10·f while f < 0.1. Online: "kT_OVRCMNWaitPlayer", "kT_OVRCMNResumingGame" with a count, "kT_OVRCMNTimeLeft" with the time.
6. **The clock** (flag 4, not minimal): `hud_draw_clock` at layout 26, in the low-time colour (`0x4C8088`) while the blink is ≥ 0.5.
7. The mail icon (flag 0x80000) at layout 61, alternating two colours every half cycle.

**Trick messages drawn** (by the slot's id; the jump table `0x46E8B0`; p = the slot's elapsed / duration). Who posts each id is in the riding code (`trick_message`, `0x117B88`, below); the meanings here are from what is drawn:

| Id | Drawn |
|---|---|
| 0 | the trick's name, wrapped (layout 29), with flag 0x4000 |
| 1 | its text at layout 18 and a widget (`0x21F380`) |
| 2 | "+%s" (layout 14) and an icon |
| 3 | the combo: "%dX", "+%s", "Combo" (layout 13) with icons |
| 4 | "X%s" twice (layout 28): the multiplier |
| 5, 6 | a coil meter (layouts 7 and 6) whose colour steps through five at p = 0.35, 0.45, 0.75, 0.85 (blending over 0.05) |
| 7 | **the score** "%d" (layout 17, the pop colour while it pops); the records board; "GOAL: %d"; versus: "OPPONENT" (red under −5,000, else by sign) and "+%d" |
| 8, 10 | a widget (`0x21ED90`) |
| 14 | its text at layout 70 (one view, flag 0x4000000) |
| 25 | a localised string (layout 56) |
| 28–32 | "BIG AIR", "LONG RAIL", "LONG PRESS", "LONG PLANT", "LONG GRAB" (the milestones) |
| 33 | "RECOVERED!" (layout 53) |
| 35, 36 | layout 21 with two text widgets |
| 37, 39, 40 | a two-part caption (`0x1F14F8`) |
| 38, 48 | a name and "%dX Combo" (layout 2): the combo's end |
| 41, 42 | an icon and a time (`hud_draw_time`) |
| 43 | an icon and "+%d" |
| 44, 50, 51 | an icon |
| 46, 47 | a localised string, layout 18 |
| 49 | "Collect +%s" (layout 1) |
| others | nothing |

**The drawing helpers:** `hud_draw_text` (`0x1F1B78`: a text at a layout record, measured, aligned, in the record's colour and layer), `hud_draw_text_wrapped` (`0x1F2AE8`: wrapped to the record's width, lines stacked by its vertical alignment), `hud_draw_quad` (`0x1F11D8`: a textured quad), `hud_draw_stack_meter` (`0x21D1E8`: a vertical meter built from a piece set, a 23 px bottom, n stacked 23 px pieces, a 31 px top, filled from the bottom with the partial piece's UV cut), `hud_draw_panel` (`0x21E828`: a box in three pieces with 36 px caps when wider than 72, pulsing), `hud_draw_clock`/`hud_draw_time` (`0x1F1708`, `0x1F1888`: two-digit fields "%02d" with fixed cells, the separator between, a narrow `1` shifted to sit centred, an optional sign and ".%02d"), `hud_glyph_text_layout` (`0x1E92F0`: a UTF-16 text whose `@name` words become button glyphs).

### HUD messages (`hud_message`, `+0xC4`)

| Message | Does |
|---|---|
| 0, 1 | hide, show |
| 2, 3, 4 | the hide count: 0, +1, −1 (not below 0). The overlays add one while open: `ov_enter_hide_hud` (`0x20A3C8`, from 29 setups) and `ov_exit` (`0x20A478`, the shared exit) |
| 5 | a song started: when its title is new, the song box starts |
| 6 | GO |
| 7 | reset: big message off, the challenge and mission bits, the message text |
| 8, 9 | the mail flash on (a message arrived: `msgcenter_add`, `0x1E3028`), off |
| 12, 13 | message text 1 set (copied, UTF-16), cleared |
| 14, 15 | message text 2 set, cleared |

### The trick messages (the HUD's queue)

The trick object (`Rider+0x790`) holds the HUD's message slots: `+0x1B0` the slots (0x9C bytes each), `+0x1B4` their count, `+0x1B8` a 64-bit set of the ids showing (rebuilt when `+0x1C0` is set; `trickmsg_active` `0x117400`). A slot: `+0x00` the id (0x34 empty), `+0x04` the duration, `+0x08` the time shown, `+0x0C`, `+0x14` values, `+0x18` the text. Ids below 0x22 have their own slot; others take a free slot from 0x23, or the one least far along (`trickmsg_slot`, `0x117A58`; `trickmsg_fill` `0x1170A8`). Posted with an id by `trick_combo_end` (0x26, and 0x18 for 0.67 s: the pop), `trick_milestone` (0x1E–0x20 and others), `trick_recover_bonus` (0x21), `trick_crash` (0x2D), `trick_sequence_end` and `trick_piece_end` (0x32, 0x23, 0x24), the reset (0x33), and `0x117FE0` (1, 0xC–0xF), `0x119400`–`0x11A7A8` (0x1A, 0x1B, 0x25, 0x27–0x31).

## The overlays (`cOVStateOverlay`)

**`ov_open`** (`0x20AB98(id)`, 45 callers) builds the overlay of that id (tag `cOVStateOverlay`, a state on the GameModule's engine, its id at `+0x98`) with the id's vtable and pushes it (phase 1). `0x20BB00` is an older copy nobody calls. Shared methods: `+0x2C` `ov_exit` (the HUD's hide count −1), `+0x64` `ov_update`, `+0x7C` `ov_draw` (the base draw); `+0x9C` the element events (focus 1, focus lost 2, select 5, back 6), `+0xA4`.

| Id | Screen (setup) | |
|---|---|---|
| 1–6 | `31paus_freeride` (`0x1F8F28`–`0x1F9130`) | **the pause menus** |
| 7 | `37beoptions` (`0x1F91D0`) | options (HUD full/minimal, camera, save) |
| 8, 9 | `40race_pre`, `41freestyle_pre` | before a race, a trick event |
| 10, 11 | `42freestyle_standings`, `43final_standings` | standings |
| 12, 13 | `finishov` (`0x1E7BF8`, `0x1E8248`) | the finish |
| 14 | (`0x20A3C8`) | an empty overlay that hides the HUD |
| 15, 16 | `61toptimes`, `62reward_list` | top times, rewards |
| 17 | `64replay` | the replay menu |
| 18, 19 | `119Save Replay` (`0x1FDC38`, `0x1FE9B0`) | save the replay |
| 20, 21, 22 | `68rival_pre`, `50multifs_pre`, `70peakchal_results` | |
| 23–28, 38 | `87yndialog` (`0x20D380`) | **yes/no dialogs**, kinds 0–5 and 6 |
| 29, 30 | `63bc_start`, `90bc_fail` | a big challenge's start, failure |
| 31 | `98enterlodge` | |
| 32, 33 | `38session` (`0x2086F0`); the map (`0x200700`) | session points; transport |
| 34 | `112messagecenter` (`0x1E3C48`) | the PDA's messages |
| 35 | `109MultiplayerStandings` | |
| 36, 37 | (`0x2110D0`, `0x212180`) | built by their own constructors; next to the code that names `121Profilesave_pda` and `122Autosave` |
| 39, 40 | `265InGameError`, `282ReadPrivateMessage` | online |

### What pausing allows

**The game-state word** (gp−0x6A0, `0x4A23D0`; read by the GameModule's tick and the riders' tick, [main.md](main.md)) takes its value from a table by kind (`0x4424F0`), and each change pushes the kind on a history (`0x5360E8`, index gp−0x69C); closing an overlay pops it. Kinds: 0 racing (0); 1 `0xFFFFFFDB`; 2 the pause menu, 3 a script's overlay, 5, 12 the message center: `0xFFFFFFDF` (everything frozen but bit 0x20); 4 and 7: 9; 9: 1; 10 `0xFFFFFFD7`; 13 all. The HUD's update stops on bit 0; the HUD still draws.

**The GameModule's tick and the overlays** (`0x230854`–`0x230B44`, step 4 in [main.md](main.md)): each tick `0x20D018`; then, in this order, the first that applies: a script's event (the script manager's queue, GameModule `+0x30` `+0x1C4`): type 8 opens overlay 29 (a big challenge's start, kind 3, a sound), type 9 opens 30 (its failure, kind 3) unless `90bc_fail` is already up, and runs the UI; a request in gp−0x1024 opens the message center (34, kind 12, a sound) and clears it; while the object at GameModule `+0xA4` (`0x2CBD40`) is on, only the UI runs (and `0x2CBDE8`); **a pause** (below); else the UI runs, then (with no pause menu up) `0x26C320`.

**Pausing** (`0x230A24`): `gamemodule_pause_wanted` (`0x231830`) looks at each human player's pad: one unplugged pauses on its own (the mask at GameModule `+0x224`), else the first with action 0x3C (Start) pressed; nothing while an online session has something pending (gp−0x21C). It may pause only when the start sequence is over (GameModule `+0x28`'s word is 0 or ≥ 10), `+0x34`'s `+0x70` isn't 1, and `ov_can_pause` (`0x20CC30`: no pause menu up, and the top state, if any, isn't a child and says yes through its `+0xCC`). Then: `0x3265A8` on the pad cache, `ov_open_pause`, kind 2, the input object listens to the pausing pad (`+0x228`), two sound calls (`0x289898`, `0x294C70`; the pause menu's setup pauses the audio too).

**Which pause menu** (`ov_open_pause`, `0x20CA58`): online 6 (with the session's 30 s and 60 s timers); a script's challenge running (`0x30B5E8`) 2; World Circuit and not free ride 1; GameModule `+0x214` = 11: 4; free ride 3; else 5.

| Menu | Options |
|---|---|
| 1 World Circuit event | Return, Restart Event, Messages, Audio, Options, Give Up |
| 2 challenge | Return, Restart Challenge, Messages, Audio, Options, Quit Challenge |
| 3 free ride | Return, Transport, Session, Messages, Audio, Options, Quit to Main |
| 4 | Return, Messages, Audio, Options, Quit to Main |
| 5 Quick Play, Multiplayer | Return, Restart Event, Audio, Options, Quit to Main |
| 6 online | Return, Options, Quit to Main (Return, Quit to Main when `0x231AA8` says so) |

Labels from `0x4417C0` (`kT_OVRCMNReturn`, `kT_OVRCMNRestartEvent`, `kT_BTNOptions`, `kT_TITLEAudio`, `kT_OVRCMNQuitToMain`, `kT_CMNGiveUp`, `kT_OVRCMNRestartChal`, `kT_OVRCMNQuitChal`, `kT_OVRCMNQuitComp`, `kT_MAPSession`, `kT_TITLETransport`, `kT_TITLEMessages`), help lines 14 further on (`help0`). With pads unplugged, or when `0x231AA8` refuses, every option but Return is disabled; GameModule `+0x214` = 11 disables Give Up.

**The pause menu's actions** (`ov_pause_event`, `0x1F8990`): focus shows the option's help and its look (enabled or not); select plays sound 6 (4 when disabled), remembers the item, plays `trans_out`, then: **Return** (or back) closes it, pops the game state, resumes the audio; **Restart Event** opens dialog 23; **Options** 7; **Audio** pushes the front end's `cFEStateAudioOptions`; **Quit to Main** dialog 24; **Give Up** 28; **Restart Challenge** 25; **Quit Challenge** 26; **Quit Comp** 27; **Session** 32; **Transport** 33; **Messages** 34.

### The yes/no dialogs (`ov_yesno_event`, `0x20D5D8`)

No closes the dialog (back too, playing `TransitionOut`), except kind 6, where No leaves without saving: `race_leave(…, 0)`. Yes, by kind:
- 0 **Restart** (23): outside the peak challenges, from the pause menu the race restarts in place (`0x230298`), else the race ends and the GameModule goes to state 13 (`0x231240`); for a peak challenge the race ends, the matching event is set up again (14, 15 or 16) and **`race_leave(…, 1)`** loads it.
- 1 **Quit to Main** (24): the race ends; in World Circuit dialog 38 (save?) follows, else **`race_leave(…, 0)`**.
- 2 restart the challenge (25): opens 29. 3 quit the challenge (26): the script manager's abort (`0x30B480`). 4 quit the competition (27): free ride is set up on the spot (type 12, kind 4), the player put back on the mountain. 5 **Give Up** (28): the player's rider gives up (`0x1253D0`). 6 (38): the profile save (`0x2110D0`).

### After an overlay closes (`ov_after_close`, `0x20CD40`)

By the closing overlay's id and the choice its menu left (gp−0x9F0): the pre-race screens start the race (gp−0xA14 = 2); the standings (10, 11) go on to: 1 restart (state 13), 2 the race's end, 3 the map, 4 the multiplayer standings, 5 the restart dialog, 6 the replay menu with the replay started, 7 the top times, 8 the quit dialog (online: `race_leave(…, 0)` at once); the top times (15) to the replay save (when chosen) or the rewards when there are any (`0x158FA0`); the rewards (16) to the next screen for the event type (`0x20A8F8`); the peak challenge's results (22) to the restart or quit dialogs.

**The finish screen** (`ov_finish_setup`, `0x1E7BF8`, id 12): screen `finishov`; the time in `pointstotal` (`0x20A1F0` formats the time); `place1`–`place6`, only the player's place shown (`0x536130`); the medal (`platinum`, `gold`, `silver`, `bronze` by the backend's interface 13) in World Circuit events and rival time events; `new_record` when the records say so; `firstrun`–`finalrun` hidden (id 13 shows them, for trick events); in Multiplayer, time challenges or after time up, `screendata` and the 3D rider view `3D Ov` hidden, else sound 14.

## The message center

`msgcenter_tick` (`0x1E14A0`, from the GameModule's tick): once, `0x1E1338`; then every 600 ticks (10 s) `0x1E1508(1)`: the PDA's foreshadowing messages (`AddForeshadowMessage`). `msgcenter_add` (`0x1E3028`) adds a message (up to 25) and flashes the HUD's mail icon. Not read further.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x397658` | `ui_engine_new` | read | The engine's fields. |
| `0x397790` | `ui_engine_load` | read | `<name>.lui` whole; its anims and textures. |
| `0x397C88` | `ui_textures_load` | read | `<name>_1.ssh` uploaded; the texture records. |
| `0x397810` | `ui_screen_load` | read | A screen by hash: its data, objects, owner. |
| `0x397B88` | `ui_engine_tick` | read | Input poll, the stack's tick. |
| `0x397948` | `ui_engine_draw` | read | The 2D state, 640 × 480, the stack's draw. |
| `0x3976C0` | — | skim | The engine's release (from the GameModule's leave). |
| `0x396C88` | `ui_anims_set` | read | Keeps the anim section. |
| `0x396C90`, `0x396DF0` | `ui_anim_new_by_id`, `ui_anim_init` | read | An anim instance for an id. |
| `0x396D18`, `0x396DC8` | `ui_anim_channel_value`, `ui_anim_channel_id` | read | A channel's value at a frame (linear keys); its id. |
| `0x397000`, `0x397130` | `ui_anim_advance`, `ui_anim_apply` | read | The playback modes; the channels to the element. |
| `0x397268`–`0x397480` | `uilist_is_end`, `uilist_unlink`, `uilist_init`, `uilist_first`, `uilist_last`, `uilist_nth`, `uilist_push_front`, `uilist_push_back`, `uilist_reset` | read | The UI's doubly linked lists (head and tail sentinels). |
| `0x3972D8`, `0x397308` | — | skim | Shared vtable thunks (157 vtables). |
| `0x397ED0`, `0x397F08` | `ui_texture_find`, — | read | A texture record, its page, by hash (`0x397F08` isn't a Ghidra function). |
| `0x397F40`, `0x397F88`, `0x398000`, `0x398038`, `0x3980B8` | `ui_font_find`, `ui_fonts_free`, `ui_fonts_add`, `ui_fonts_from_lui`, `ui_fonts_load` | read | The fonts. |
| `0x398168`–`0x398460` | — | skim | The group's methods: each over its children (load, draw `0x3983B8`, the thread to children `0x398460`). |
| `0x3984E8` | `ui_icon_load` | read | The icon's record. |
| `0x3985C8` | — | skim | The icon's draw. |
| `0x39C1D8` | `ui_screen_set_data` | read | Unpacks (RefPack) and points at the sections. |
| `0x39C278`, `0x39C2C8` | `ui_screen_find_frame`, `ui_screen_find_thread` | read | A thread frame record by frame, by label. |
| `0x39C3C0` | `ui_screen_play_thread` | read | Starts a thread. |
| `0x39C4C8` | `ui_thread_step` | read | A thread's frame: its commands. |
| `0x39C718`–`0x39C9E8` | `ui_thread_cmd_stop`, `_goto`, `_start`, `_animate`, `_object`, `_event`, `_state_running`, `_state_close`, `_end_state` | read | The commands (table above). |
| `0x39C068`, `0x39C310` | — | skim | Stop a thread; the playing thread. |
| `0x39CA20` | `ui_screen_create_objects` | read | The screen's objects. |
| `0x39CBC8` | `ui_object_new` | read | An object by type. |
| `0x39D2C8` | `ui_screen_tick` | read | Runs and ends threads. |
| `0x39D3B0` | `ui_screen_find_object` | read | An object by hash. |
| `0x39DDF0` | `uistate_new` | read | The state's fields. |
| `0x39DEE0`, `0x39DFF0`, `0x39E010`, `0x39E058` | — | skim | The base state's destroy, exit, start, end. |
| `0x39E060` | `uistate_input` | read | Input to the state and its elements. |
| `0x39E1D8` | `uistate_notify_default` | read | A child's news: its transition in again. |
| `0x39E208` | `uistate_draw` | read | Before-draw, then each screen's root. |
| `0x39E3B8` | `uistate_tick_screens` | read | Each screen's tick. |
| `0x39E408`, `0x39E498` | `uistate_hide_object`, — | read, skim | An object by name hidden, shown. |
| `0x39E730` | `uistack_draw` | read | The stack, then the residents. |
| `0x39E800` | `uistack_step` | read | The phases. |
| `0x39EC50` | `uistack_tick` | read | The step; the residents' updates. |
| `0x39ECE0`, `0x39ED88`, `0x39EDE0`, `0x39EE70`, `0x39EF50`, `0x39F528` | `uistack_close_top`, `uistack_add_resident`, `uistack_push_child`, `uistack_push`, `uistack_push_replace`, `uistack_find` | read | The stack's operations. |
| `0x39E5E0`, `0x39E6B0`, `0x39F308`, `0x39F5D8` | — | skim | The stack's bookkeeping: activate the next, the top. |
| `0x39F680` | `ui_element_new` | read | The element's fields. |
| `0x39F950` | `ui_element_load` | read | The common record header. |
| `0x39FB98` | `ui_element_set_channel` | read | The animation channels. |
| `0x39F818`, `0x39F888` | — | skim | Attach, stop an element's anim. |
| `0x39FE98`, `0x39FF40` | `ui_text_new`, `ui_text_load` | read | The text element. |
| `0x3A07A0`, `0x3A0B50` | `ui_text_set_raw`, `ui_text_set_id` | read | A text by string, by key. |
| `0x3A0138` | — | skim | The text's draw. |
| `0x1E9A78` | `hud_new` | read | The HUD's constructor. |
| `0x1E9B18` | `hud_setup` | read | Textures, fonts, the meters' pieces and counts, the hint texts. |
| `0x1EA978` | `hud_update` | read | Above. |
| `0x1EC440` | `hud_draw` | partly read | Above: each element's condition, layout and text; the individual widgets not all followed. |
| `0x1EC238` | `hud_message` | read | The HUD's messages. |
| `0x1E9240`, `0x1E9268`, `0x1E92D8`, `0x1E91F0`, `0x1E9218` | `hudlayout_pos`, `hudlayout_size`, `hudlayout_scale`, `hudlayout_colour`, `hudlayout_colour_argb` | read | A layout record's fields (the last turns ARGB into RGBA). |
| `0x1E9528`, `0x1E92F0` | `hud_glyph_text_set`, `hud_glyph_text_layout` | read | A text with button glyphs. |
| `0x1E9588`, `0x1E95E8` | — | skim | "Press X to skip"'s text; drawing a glyph text. |
| `0x1F1140`, `0x21E798`, `0x21E7F0` | `hud_place`, `hud_align_x`, `hud_align_y` | read | A record's place on screen (alignment, mirroring). |
| `0x1F11D8`, `0x1F1B78`, `0x1F2AE8` | `hud_draw_quad`, `hud_draw_text`, `hud_draw_text_wrapped` | read | Above. |
| `0x1F1708`, `0x1F1888` | `hud_draw_clock`, `hud_draw_time` | read | Above. |
| `0x21F6A8` | `hud_draw_finished` | read | Above. |
| `0x21D1E8`, `0x21E828`, `0x21EA48` | `hud_draw_stack_meter`, `hud_draw_panel`, `hud_draw_panel_piece` | read | Above. |
| `0x1F1380`, `0x1F14F8`, `0x1F1E70`, `0x1F2330`, `0x1F2628`, `0x1F2DF8` | — | skim | Text-and-panel widgets (message texts use `0x1F2DF8`, panels `0x1F1380`). |
| `0x21D9E8`, `0x21E1F8`, `0x21ED90`, `0x21F380`, `0x21F9F8`, `0x21FD80`, `0x2204E8`, `0x220B18`, `0x220108` | — | skim | HUD widgets: `0x2204E8` the song box, `0x21F9F8` "%d/%d", `0x220B18` the replay blink; the rest not followed. |
| `0x20EDE8`, `0x20FB88` | — | skim | The percent widget ("%d%%") and its companion (flag 0x10000000). |
| `0x20AB98` | `ov_open` | read | Above. |
| `0x20BB00` | — | skim | An unused copy of `ov_open`. |
| `0x20CA58` | `ov_open_pause` | read | Which pause menu. |
| `0x20CC30` | `ov_can_pause` | read | Above. |
| `0x20CBE8`, `0x20D018`, `0x20D158`, `0x20D1D8` | — | skim | Is the pause menu up; per-tick overlay check; the PDA template; an overlay clean-up. |
| `0x20E948`, `0x20E928`, `0x20A478`, `0x20A3C8` | `ov_update`, `ov_draw`, `ov_exit`, `ov_enter_hide_hud` | read | The overlays' shared methods. |
| `0x1F8F28`, `0x1F8F90`, `0x1F8FF8`, `0x1F9060`, `0x1F90C8`, `0x1F9130` | `ov_pause1_setup` … `ov_pause6_setup` | read | Each menu's options, then `ov_pause_setup`. |
| `0x1F81B0` | `ov_pause_setup` | read | The screen, the items' labels and states, the audio paused. |
| `0x1F8990` | `ov_pause_event` | read | Above. |
| `0x1F8490`, `0x1F8608`, `0x1F8770`, `0x1F8930`, `0x1F8950`, `0x1F8E40` | — | skim | The pause menu's transition in, start, update ("NewMail"), exit, back, highlight. |
| `0x20D380`, `0x20D538` | — | skim | The yes/no dialog's setup (`87yndialog`, title by kind), its menu. |
| `0x20D5D8` | `ov_yesno_event` | read | Above. |
| `0x20CD40` | `ov_after_close` | read | Above. |
| `0x1E7BF8` | `ov_finish_setup` | read | Above. |
| `0x1E8248`, `0x1E80E0`, `0x1E81A8`, `0x1E81F8`, `0x1E8218`, `0x1E8800` | — | skim | The trick events' finish; the finish's update and events (`0x231310`). |
| `0x1E14A0`, `0x1E3028` | `msgcenter_tick`, `msgcenter_add` | read | Above. |
| `0x1F31D0` | `ov_pulse_tick` | read | A phase that runs 0–2 by a step (gp−0x555C), when on. |
| `0x231830` | `gamemodule_pause_wanted` | read | Above (gameflow area). |
| `0x117400`, `0x117A58`, `0x1170A8` | `trickmsg_active`, `trickmsg_slot`, `trickmsg_fill` | read | The trick message slots (riding area). |
| `0x394108`–`0x396C68` (110) | — | skim | Not UI: the graphics manager's methods (27 of its vtable's entries are here) and light instances; [render.md](render.md). |
| `0x3985B0`–`0x3994C0` (7) | — | skim | The icon's draw, the list box's constructor. |
| `0x3998D0`–`0x39A2F8` (11) | — | skim | List box strings (`UILISTBOXSTR`, `UILBAscii`, `UILBStrID`). |
| `0x39A340`–`0x39B1F0` (11) | — | skim | List box entries (`UIListBoxEntry`); the menu's input (`0x39A478`), update (`0x39AB50`) and draw (`0x39B1F0`). |
| `0x39B2B0`–`0x39C068` (21) | — | skim | Element methods (`0x39B4B0`, 44 callers), slider and progress. |
| `0x39D410`–`0x39DDD8` (10) | — | skim | Screen methods and its destroy (`0x39C0A8`). |
| `0x3A0850`–`0x3A2718` (28) | — | skim | Text templates and scrolling text (`UITEXTTEMP`, `UITextUStr`, `UITextLine`, `UITEXTSCBUF`, `UITXTSCRSTR`). |
| `0x396C88`–`0x397130` (12) | — | read, skim | The anims (rows above; `0x396EF8`–`0x396FB8` small accessors). |
| `0x397658`–`0x397C88` (9) | — | read, skim | The engine (rows above; `0x397B68`, `0x397BC8` not followed). |
| `0x397ED0`–`0x3984E8` (15) | — | read, skim | Textures, fonts, the group (rows above). |
| `0x39C0A8`–`0x39D2C8` (25) | — | read, skim | Screens and threads (rows above; `0x39C0A8` the screen's destroy). |
| `0x39DDF0`–`0x39F638` (37) | — | read, skim | States and the stack (rows above; the rest small accessors and bookkeeping). |
| `0x39F680`–`0x39FE80` (18) | — | read, skim | Elements (rows above; `0x39FAB0`–`0x39FE80` default methods). |
| `0x39FE98`–`0x3A07C0` (11) | — | read, skim | The text element (rows above). |
| `0x1E91F0`–`0x1F2DF8` (26) | — | read, skim | The HUD (rows above). |
| `0x21D1E8`–`0x21FD80` (12) | — | read, skim | The HUD's widgets (rows above). |
| `0x1E7BF8`–`0x1E8938` (10) | — | read, skim | The finish overlays (12, 13; rows above). |
| `0x1F81B0`–`0x1F9130` (16) | — | read, skim | The pause menus (rows above). |
| `0x3A2DD0`–`0x3A3A98` (12) | — | skim | The vector element (`UIVectorClr`, `UIVectorVtx`, `UIVectorVtxRdr`), the scroll. |
| `0x1E0008`–`0x1E1318` (144) | — | skim | The front end's tail (`86multiplayermode`) and small state methods; for the front end's round. |
| `0x1E1338`–`0x1E3AC0` (47) | — | skim | The message center's data: messages, characters' names (`kT_CHAR…`). |
| `0x1E3C48`–`0x1E5AE8` (32) | — | skim | The message center overlay (34) and the message view (`cOVState_ViewPopup`, `113ViewMessage`). |
| `0x1E5BC8`–`0x1E6688` (6) | — | skim | Freestyle standings (10): riders, runs, `@TextPulseWhiteOrange`. |
| `0x1E66B0`–`0x1E7BD0` (9) | — | skim | Final standings (11): `timePoints%d`, help texts, chat. |
| `0x1E8968`–`0x1E8F18` (6), `0x1E8F48`–`0x1E9010` (3), `0x1E9038`, `0x1E9178` | — | skim | Peak challenge results (22), multiplayer standings (35), a high score list. |
| `0x1F3108`–`0x1F3748` (8) | — | skim | The loading text (`kT_ovrcmnloading`), `ov_pulse_tick`, `0x1F3228`. |
| `0x1F37D8`–`0x1F4770` (13) | — | skim | The lodge (`28lodge`), quit and save prompts, profile load, rider details, cheat characters: front-end states. |
| `0x1F4878`–`0x1F54F8` (15), `0x1F5550`–`0x1F6F78` (14) | — | skim | Buying attributes (`33buyattribs`, `UITRICKBUY`); career stats and highlights (`35car_stat`). |
| `0x1F71E0`–`0x1F7848` (16) | — | skim | Enter the lodge (31), a big challenge's start (29) and failure (30). |
| `0x1F79A0`–`0x1F8160` (6) | — | skim | Top times (15). |
| `0x1F91D0`–`0x1FAB50` (7) | — | skim | The options overlay (7). |
| `0x1FAB60`–`0x1FB5D0` (11) | — | skim | Online errors (39): cancel, continue. |
| `0x1FB700`–`0x1FDBD0` (16) | — | skim | The pre-race screens (8, 9, 20, 21). |
| `0x1FDC38`–`0x1FF3F8` (19) | — | skim | Saving the replay (18, 19): the memory card. |
| `0x1FF5D8`–`0x1FFFC0` (7) | — | skim | The rewards (16): cash, boards. |
| `0x200260`–`0x2086C0` (42) | — | skim | The peaks and the map: the transport overlay (33), peak goals and locks. |
| `0x2086F0`–`0x20A0D0` (19) | — | skim | Session points (32): the map's icons. |
| `0x20A1F0`–`0x20A940` (9) | — | skim | Time formatting (`%02.0f:%02.0f`), help text, the PDA template, `0x20A8F8` (the next screen by event type). |
| `0x20CBA0`–`0x20E860` (25) | — | skim | The pause checks, the yes/no dialog, the replay menu (17: `0x20DCB0`, `0x20DF80`, `0x20E578`). |
| `0x20E980`–`0x210940` (15) | — | skim | Trophy (`34trophy`), percent complete. |
| `0x210988`–`0x212180` (22) | — | skim | Private messages (40), the keyboard, the profile save (36). |
| `0x2121E0`–`0x2127D0` (9) | — | skim | The autosave (37); `0x212550` (leaves to the front end's states). |
| `0x212830`–`0x21C7E0` (8) | — | skim | The module's static constructor (40 KB: message tables, the HUD's texture hashes and glyph table). |
| `0x21C808`–`0x21D1A8` (39) | — | skim | The overlays' destructors. |
