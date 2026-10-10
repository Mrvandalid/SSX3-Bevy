# The HUD, the in-race screens and the UI framework

What the player sees on screen during a race, and the framework under it (PLAN.md Phase A, first pass, 2026-10-06). Areas: the UI framework (`ui`, `0x394000`–`0x3A4000`), the in-race overlays and the HUD (`0x1E0000`–`0x200000` of `ui-screens`, and `ui-screens2`). Read: the engine, the state machine and its stack, the `.LUI` file's layout, screens, elements, threads and animations; the HUD's setup, update, messages and the outline of its draw (each element's condition, layout record and text); the overlay factory, the pause menus and their actions, the yes/no dialogs, the post-race chain and the finish screen. Not read yet: most element types' draw code, the text element's formatting, most results screens' contents, the message center. The front end's states (`cFEState…`) are left for their own round; the overlays reuse the same framework.

## The UI engine (`UIEngine`)

Built by the GameModule's load (`0x22EBB8`, at `0x22F3C8`): 0x70 bytes (`ui_engine_new`, `0x397658`), kept at **GameModule+0x48**; loaded from `data/ui/ov` (`ui_engine_load`, `0x397790`: `data/ui/ov.lui`, then `OV_1.SSH`). The front end has its own engine on `FE.LUI` (`0x232A60`, `0x232CF8`, `0x233310`).

| Field | |
|---|---|
| `+0x04` | the `.LUI` file, loaded whole (`0x3E1418`) |
| `+0x08` | the fonts (the game manager's `+0x88`; below) |
| `+0x0C` | the input object (`OVUIInput`, 0x1C bytes, vtable `0x46CE10`): `+0x164` select a pad, `+0x16C` pad present, `+0x144`/`+0x14C` button tests, `+0x174` poll |
| `+0x10` | the localised strings (the game manager's `+0x8C`; vtable at `+0x04`, `+0x24` looks a key's hash up, 0 if none) |
| `+0x14` | the UI sounds (`OVUISound`, 8 bytes, `0x1A2F70`): `+0x14` plays a sound id (1 move, 2 move up or down, 3 back, 4 refused, 5 help, 6 accepted; [frontend-online.md](frontend-online.md)) |
| `+0x18` | **the stack**: a list of states (below); `+0x34` the resident states (the HUD) |
| `+0x50` | the anim section of the `.LUI` (`ui_anims_set`, `0x396C88`) |
| `+0x58` | the texture table (`ui_textures_load`, below) |

**Each tick** (`ui_engine_tick`, `0x397B88`, from the GameModule's tick at three places, below): the input object's poll, then `uistack_tick` (`0x39EC50`): the stack's state machine (`uistack_step`, run a second time when a state closed), then every active resident state's update (`+0x64`) and its screens' tick.

**The draw** (`ui_engine_draw`, `0x397948`, from the GameModule's draw at `0x22BFB8`): a render state pushed (the default `0x500E20`), the 2D mode, an orthographic view **0, 0 to 640 × 480** (depth −1 to 1), Z writes off and ZTST always, ATST always, AREF 0x14, ALPHA_1 mode 5 ((Cs − Cd)·As + Cd, plain alpha blending), both clamps (`render.md`, the render state); then `uistack_draw` (`0x39E730`): **the stack's states first, then the residents**, each drawn (`+0x7C`) when its flag bit 3 is set.

**Widescreen** (read 2026-10-08). The orthographic view (the graphics manager's `+0xD4`, `0x376F98`) maps 640 × 480 onto the current view's viewport, and just before `ui_engine_draw` the GameModule's draw (`0x22BCAC`) sets the viewport to the whole screen (`+0xBC`, `0x3765B0`), which the screen window clamps: y at least `+0x6B98` × the height, the height at most `+0x6B9C` × it. The screen window comes from the screen mode (`+0x144`, `0x377490`; from the options word's bits 20–21 by `0x228C50`; the options' first value from the console's screen setting, `0x14F4F8`: its 1 gives mode 2, its 2 mode 1): **mode 0** (4:3) the whole frame, projections × 1; **mode 1** (16:9) a band from 0.125 to 0.875 of the height, and the 3D projection's x and y × 0.75 (`+0x6BA0`, `+0x6BA4`, read by `render_set_projection`), so the HUD's 640 × 480 is squeezed into the band with the picture, which a 16:9 set zooms to fill; **mode 2** (anamorphic) the whole frame, the 3D projection's x × 0.75, the HUD as in 4:3, which a 16:9 set stretches across. Either way, on the display they're for, the HUD's space spans the 16:9 screen, 4/3 wider than its shape: the port stretches it across a window wider than 4:3 (`crate::hud`).

## The `.LUI` file

Its layout (sections, the compressed screen data, the 11 object types, the thread commands, the animation channels) is in [docs/formats/lui.md](../formats/lui.md).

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

**The stack** (`UIEngine+0x18`): `uistack_push` (`0x39EE70`, what `ov_open` uses) puts a state on top; with the stack empty it starts in phase 2, else a running top goes straight to phase 7 (closing, destroyed if asked) and the new one waits. `uistack_push_child` (`0x39EDE0`) opens a child over its parent; `uistack_push_replace` (`0x39EF50`: a top state that is active, not resident and before phase 6 goes to phase 6, to be destroyed, and the new one waits in phase 1; else the new one is active in phase 2; either way in front); `uistack_close_top` (`0x39ECE0`, n states to phase 6, destroyed); `uistack_add_resident` (`0x39ED88`: bits 5 and 6, its setup at once, onto the resident list).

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

### The screen engine at run time (read 2026-10-08 for the overlays)

Ported in `ssx3_hud::ui` (screens, threads, anims, elements, the menu's input) and `ssx3_hud::overlay` (the states).

**Making the elements** (`ui_screen_create_objects`, `0x39CA20`): each record in order made by type (`ui_object_new`, `0x39CBC8`) and pushed onto the screen's object list, which is the root group's child list (the root is the screen's `+0x40` group, its list at `+0xB4`); a group or menu takes the children it names off that list into its own, in its own order (so a child is made before its group). Then the state's `+0x94` hears of each object. Element types' vtables: group `0x494358`, menu `0x494298`, icon `0x494418`, text `0x493EF8`, vector `0x493B28`, pair `0x4941D8`, slider `0x493CB8`, progress `0x493D78`, scroll `0x493E38`. Their slots: `+0x24`–`+0x4C` set bits 1–6 of the flags (`+0x3C` is activation: a group passes it to its children, `0x398188`; a menu focuses its item, `0x39A478`), `+0x54` load, `+0x5C` set the colour (four floats to `+0x1C`), `+0x64` set a channel, `+0x6C` a command's values, `+0x74` find by hash, `+0x7C` input, `+0x8C` draw `(x, y)` (the parent's offset), `+0x9C` tick `(thread frame)`, `+0xA4` its size (`+0x60`, `+0x64`).

**The element's fields beyond the table above** (`ui_element_new`, `ui_element_load` `0x39F950`): flags `+0x14`: bit 0 the record's bit 6 (a menu runs down rather than across), bit 2 a text's string is in place, bit 3 enabled (a text without it takes its disabled colour), bit 4 active (a menu takes input; an item focused), bit 5 passed over (a menu skips the item; a group or menu takes no input), bit 6 drawn (the record's bit 9, through `+0x4C`), bit 7 the record's bit 7 (a menu wraps round; a text wraps), bits 8–12 the record's bits 0–4 (**the layer is these + 9**), bits 13–18 **the alignment** (channel 12; `0x39FA08`: bit 13 top, else bit 15 bottom, else centred; bit 16 left, else bit 18 right, else centred; 0x1204B starts top-left). `+0x1C`–`+0x28` the colour A, R, G, B (1, 1, 1, 1), `+0x2C`–`+0x34` turns about x, y, z (radians), `+0x44`–`+0x4C` the place, `+0x50`–`+0x58` the scale (1), `+0x60`, `+0x64` the box (channels 6 and 7), `+0x6C`, `+0x70` its sounds (4 refused, 6 accepted), `+0x0C`/`+0x10` the anim on it and its mode, `+0x3C` the record from `+0x0C`: **ten u16 thread frames, one per event** (`0x39FAC8`; 0xFFFF none): 0 focus, 1 focus lost, 2 chosen, 3 back, 4 option, 5 misc, 6–9 the menu's own moves.

**Commands to objects** (thread command 0x21, `ui_thread_cmd_object`): the object's anim stopped (`0x39F888`), then its `+0x6C` with (count, pairs of s16 channel and s16 value): the base (`0x39FCA8`) sets the channels as `ui_element_set_channel` does (0 x, 1 y, 3–5 turns × 0.017444445, 6, 7 the box, 9, 10 the scale × 0.01, 12 the alignment, 13–16 the colour × 1/255, `0x4A0528`…); so a screen's first frames place and colour its objects. **Anims** (command 0x20, `0x39F818`): a new instance each time (`ui_anim_init`: last frame and start unset), mode 0 keeping the frame record's frame as its start, mode 2 running from its end (`0x396FB8`). Each tick after the threads, `ui_screen_tick` gives the root the main thread's frame (else the first thread's, else 0xFFFF; `0x398460`): children first, each element applies its anim (`ui_anim_apply`: in mode 0 the anim's frame is the thread's frame less its start, nothing before the start or when unchanged; a frame not yet applied and within the anim sets every channel through `+0x64`) then advances it (`ui_anim_advance`). A channel of one key gives 0 (`ui_anim_channel_value`'s loop never reaches its value). **Threads**: a new one (`0x39C3C0`) starts at its frame, last 0xFFFF, step 1; a main one (not alongside) stops the main thread. A thread steps only while its frame differs from the last run (at an end frame it rests); a thread a command starts runs in the same tick (the list is walked to its end). 0x11 sets the frame after the step; 0x41 stops the thread and sets phase 7; 0x42 phase 3; 0x43 deactivates the root (`0x398188(root, 0)`) and sets phase 6.

**Groups** draw (`0x3983B8`) each child with bit 6 at the offset plus the group's place, and pass input (`0x3982E8`) to each child in turn until one takes it, unless passed over. **Icons** (`ui_icon_load` `0x3984E8`: `+0x74` bit 1 from the record's `+0x20` bit 2, a flip across; bits 2–3 from its bits 0–1, quarter turns of the texture's corners; `+0x7C` the texture by hash; `+0x80`/`+0x84` the record's size × 0.01, unused by the draw) draw (`ui_icon_draw`, `0x3985C8`) a quad: the texture's corners (no texture: page `+0x78` whole, else untextured), flipped and turned; the box its `+0xA4` size × its scale, placed by its alignment at its place plus the offset; its corners turned by its angles about x, then y, then z, about its own place (the parent's offset is in the corners but not the pivot); its colour × 128 on all four vertices; layer + 9. **Texts** (`ui_text_load` `0x39FF40`): **the record's `+0x20` bits 0–1 choose the font** (`0x3A0040`: the engine's list, `fefont`, `hudfont`), `+0x22` bit 0 a shadow (vtable `+0xBC`, `+0x74` bit 2), whose colour is the record's `+0x29`–`+0x2B` / 255 with the element's alpha and whose offset is (2, 2) (`0x4A5460`, set by `0x3A3A98`); the key at `+0x24`. **Setting and refreshing a text** (read 2026-10-09 for the wrap): `ui_text_set_id` (`0x3A0B50`) only keeps the key (`+0xB0`) and clears flag bit 2 (vtable `+0x2C` with 0), so the old lines stay; the string is fetched when the text is next drawn: its draw starts with the refresh (vtable `+0x84`, `0x3A0078`) when it has no string (`+0xB4` null) or bit 2 is clear, so a key set before a screen's first frames is wrapped to the box those frames set. **The refresh** (`0x3A0078`): nothing without a key or a strings object; the key looked up (the strings object's `+0x24`); found, with the element's bit 7 (the record's: a text wraps) or `+0x74` bit 6 **the wrap** (`0x3A0850`), else the lines at once (`0x3A0A00`); not found, the old lines kept; either way bit 2 set (vtable `+0x2C` with 1). **The wrap** (`0x3A0850`, `ssx3_hud::ui::wrap_text`): the string copied, then from its start a sum of each character's advance (`font_glyph_advance`, `0x3927B0`: the glyph found as `font_measure` finds it, its signed advance byte as a float, 0 with none; not the font's scale) × the element's x scale (`+0x50`); a space's index kept as the last space (before the test); once the sum passes the box's width (`+0x60`, `c.lt.s`: strictly) with a space kept, that space becomes CR, the sum 0, the space forgotten and the scan goes on from the character after it; a doubled backslash (two of gp+0x16D0's 0x5C, `\\`) clears the sum and the space and is stepped over; a CR already in the string adds its advance (none) and resets nothing; a word with no space before it on its line is never broken. Then the lines. **The lines** (`0x3A0A00`, `ssx3_hud::ui::split_lines`): bit 2 set, `+0x74` bit 3 set (vtable `+0xC4`), the old lines freed (`0x3A0688`); a string of more than 800 characters leaves none; else copied (`+0xB4`, its length + 1 at `+0xB8`), counted (`0x3A06E0`: 1 + each CR and each doubled backslash; `+0xA8`, and `+0xBA`), and with more than one line each break written as 0 and each line's start kept (`+0xAC`; a doubled backslash ends a line and both characters are dropped). **A raw text** (`ui_text_set_raw`, `0x3A07A0`: the key cleared; `0x3A07C0`): bit 2 set, `+0x74` bit 3 cleared, and an ASCII string shorter than 511 widened (`0x397628`) and split into lines (`0x3A0A00`) at once; with no key its refresh does nothing, so a raw text is never wrapped. Its draw (`ui_text_draw`, `0x3A0138`): after the refresh, with the strings object's word bit 27 set (a test of the box, never set in a race) every line is drawn as as many 'W's as fit the box's width (`0x3926F8`); with `+0x74` bit 6 (set through vtable `+0xDC`, `0x3A5A38`; not by the race's screens) and more than one line only the first is drawn, as "%s..." (`0x4A4148`); else the font at the element's scale; each line's box (`0x391D40`'s width with the shadow, the font's line height × the scale) placed by the alignment at its place plus the offset, drawn with `0x391980` (the 16-bit `font_draw`, glyphs through the graphics manager's `+0x28C`); lines a line height + 3 apart; colour the element's (`+0x88` when bit 5 and `+0x74` bit 4, `+0x98` when bit 3 clear and `+0x74` bit 5). **Vectors** (`ui_vector_load`, `0x3A3010`): the record's `+0x20` (s8) the vertex count, `+0x21` the triangle count, `+0x22` bit 0 indexed, `+0x24` three byte indices a triangle; the positions start at 0, the colours unset. Their channels (`0x3A3220`) and commands (`0x3A3358`, no turns among the base channels) from 0x15: vertex (id − 0x15) / 9, field (id − 0x15) mod 9: 0–2 x, y, z, 3–4 a pair at `+0x88`, 5–8 the colour A, R, G, B (0–255). The draw (`ui_vector_draw`, `0x3A3548`): positions × the scale (x, y) at its place plus the offset, untextured, layer + 9; indexed through the graphics manager's `+0x244` (`0x379710`: Gouraud triangles, R, G, B as given, A × 0.5 against the GS's 0x80), else a strip through `+0x24C` (`0x381610`, `0x384B20`) with all four × 0.5.

**Menus** (`UIMenu`, 0xA8 bytes; load `0x39A610`: the item count `+0x96` and how many show `+0x97` from its children; `0x39A650` the directions `+0x91` up 0, `+0x92` down 1, `+0x93` left 2, `+0x94` right 3, the input object's `+0x14` ids): `+0x95` the selected item, `+0x98` the first shown, `+0xA0` the focused element, `+0xA4` a selection waiting (0xFF none), `+0x90` flags (bit 0 focus threads alongside, bit 2 ask the state which items it may stop on, bit 3 no move sound). **Activation** (`ui_menu_activate`, `0x39A478`): off, the focused item's event-1 thread, it deactivated, the state told 2; on, the waiting selection taken, else the focused item activated (its event-0 thread, the state told 1), else the first item not passed over (`0x39B300`) selected. **Selecting** (`ui_menu_select`, `0x39B4B0`): while the menu or its state isn't active, kept waiting; else the shown window moved to it and the item focused (`ui_menu_focus`, `0x39A888`: the old item's event-1 thread, deactivated, told 2; the new told 1, activated, its event-0 thread alongside or as the main thread). **Input** (`ui_menu_input`, `0x39AB50`, the menu's `+0x7C`): nothing when passed over, with no focused item, or not active; forward is right across or down when running down (the menu's event-9 or event-7 thread, then the next item, `0x39A6A0`), back left or up (event 8 or 6, `0x39A798`), wrapping round only with bit 7; a change focuses the item (`ui_menu_moved`, `0x39A9E8`) and plays sound 1, no change the focused item's `+0x6C` (4), bit 3 none. Else on the selected item: `UINext` tells the state 5 and asks `+0xA4` 6; `UIPrevious` 6 and 7; `UIMisc` 8 and 9; `UIOption` 7 and 8; `UISelect` 4 alone. The answer's bit 0x100 plays the item's thread for event 2, 3, 5 or 4; bit 1 plays the focused item's `+0x70` sound, else bit 0x10 its `+0x6C`. The sound goes to the UI sounds' `+0x14`.

**More of the menu** (read 2026-10-10 for the front end's rules): before its own moves, `ui_menu_input` gives the input to **the focused item** (its `+0x7C`) when the item is enabled (bit 3) and not passed over (bit 5); an item that takes it ends the menu's input (a pair or a list box answers its own buttons). The next and previous items (`ui_menu_next` `0x39A6A0`, `ui_menu_prev` `0x39A798`, `ui_menu_first` `0x39B300`, 0xFF for none) skip items passed over, or, with `+0x90` bit 2, ask the state (`+0xA4` with 1 and the index: may it stop there). **`ui_menu_set_count`** (`0x39B2B0`): the selected item 0, the count `+0x96` given, bit 2 set, as many shown as it has children, the first shown 0: a menu over a list its state keeps, its children the rows. When a move scrolls the window (`ui_menu_moved`), the state is asked 2 (up, with the item) or 3 (down, with the new first) and then 4 with the first shown (a state keeping the list shows its rows from there); after the focus, 5 with the first shown.

**Pairs, list boxes and progress bars** (read 2026-10-10; `ui_object_new` `0x39CBC8` cases 0x15, 0x12, 0x19):
- **The pair** (`UIPair`, 0x80 bytes, vtable `0x4941D8`): flag bit 1 set as it is made; its record's `+0x20` and `+0x24` name **a label** (`+0x78`) and **a value** (`+0x7C`, its flag bit 0 cleared: it runs across), both taken off the list they were on. Its load is the base's (`0x39B600`). Drawn (`ui_pair_set_drawn` `0x39B6A0`): its bit 6 and both children's. Activation (`ui_pair_activate` `0x39B728`): bit 4, the label (de)activated, the value's event-0 (or event-1) thread alongside, it (de)activated and the state told 1 (or 2) with the value. Its draw (`0x39BC80`) and refresh (`0x39B960`, vtable `+0x84`) are its children's, at its place plus the offset, drawn or not. **Its input** (`ui_pair_input` `0x39BA28`): `UINext` tells the state 5 with the pair and asks its `+0xAC` 0 (bit 0x100 plays the pair's event-2 thread alongside); `UIPrevious` 6 and 1 (event 3); `UISelect` 4; the answer's bit 1 plays the pair's `+0x70` sound, else bit 0x10 its `+0x6C`; with none of them, the value's input.
- **The list box** (`UIListBox`, 0x31C bytes, vtable `0x494108`; `ui_listbox_new` `0x3992B8`): `+0x74` bit 2 set at first, up to 32 **choices** of 20 bytes from `+0x98` (`+0x00` a string key's hash, `+0x04` the wide string, `+0x08` the ASCII one, `+0x0C` the value), `+0x318` their count, `+0x319` the selected one, `+0x88` the greyed colour (from `0x4C60C8`). Its load (`0x399370`): `+0x74` bits 0–1 the font (the record's `+0x20`), bit 2 the record's `+0x22` bit 0 (vtable `+0xBC`, `0x3A5228`: a shadow, its colour the record's `+0x24`–`+0x27` / 255 at `+0x78`), and flag bit 7 set (it wraps round). Its choices: `ui_listbox_add_key` (`0x39A0B8`: the key's string looked up in the strings object and kept; without it the count still rises and the choice is left as it was), `ui_listbox_add_ascii` (`0x399F48`: widened), `ui_listbox_clear` (`0x39A1C0`: the strings freed, none, the first selected), `ui_listbox_find` (`0x39A2B8`: the first with a value), `ui_listbox_select` (`0x39A2F8`: when there is one), `0x39A288` (the selected one's value, 0 past the last). **Its draw** (`ui_listbox_draw` `0x399A50`): nothing without choices; the selected choice's string (the first's with `+0x74` bit 4) drawn as a text's line: its font (`0x399470`) at the element's scale, its colour, or the greyed one while passed over (flag bit 5) and `+0x74` bit 5 (vtable `+0xC4`, `0x3A5258`), the shadow at (2, 2), the line's box placed by its alignment at its place plus the offset, at its layer; the box test of the strings' word bit 26 as the text's. **Its input** (`ui_listbox_input` `0x3994C0`): nothing without choices; across (flag bit 0 clear), left takes the choice before and right the next; running down, down the one before and up the next; past an end it wraps round with flag bit 7; a change (a wrap included) tells the state 9, then the state's `+0xB4` is asked 0 left, 1 right, 2 up, 3 down (bit 0x100 the event-8 thread back, event 9 forward; bit 1 plays sound 1 itself, else bit 0x10 its `+0x6C`); else `UIPrevious` tells 6 and asks 4 (event 3; bit 1 its `+0x70`). Its refresh (`0x399978`) fetches each keyed choice's string again (`0x3998D0`) and marks it in place.
- **The progress bar** (`cUIProgress`, 0x88 bytes, vtable `0x493D78`): the record's `+0x20` and `+0x24` name **the back** (`+0x74`) and **the bar** (`+0x78`); its load (`ui_progress_load` `0x39BE18`) sets the maximum `+0x80` to 10 and `+0x84` to 100 (read by nothing found). **`ui_progress_set`** (`0x39BF78`, the owner's call): the value at `+0x7C`; the back's box got (vtable `+0xA4`, `0x3A47E0`: `+0x60`–`+0x68`); with a bar and a maximum, its width (or its height when the bar runs down, flag bit 0) × value ÷ maximum (as floats) set as the bar's box (`+0xAC`, `0x3A4800`). **A vector's size** is its own (vtable `0x493B28`): got (`0x3A38C0`), the extent of its points across x and y (min and max from ±1000), the caller's default (`0x4FEAD8`, bss) without points; set (`0x3A3988`), with exactly four points, the second, third and fourth remade from the first as the rectangle of that size (across; across and down; down), and the box kept. The character select's bars (`0pb`–`6pb`, `overall`) are vectors in vectors, so the bar's quad is cut to the stat's share of the back's width. Its draw (`0x39BE50`): with both children, each drawn at its place plus the offset, drawn or not. Its tick (`0x39BEE8`): its anim, then the bar's and the back's ticks.
- **The greyed colour** `0x4C60C8` (16 bytes, copied by `ui_text_new`, `ui_listbox_new`, the rules' greyed rows and three other front-end and overlay functions) lies in the bss, and `code-refs` finds only loads of it; at run time (PCSX2, 2026-10-11) it holds the floats (0.5, 0, 0, 0), alpha first: black at half the alpha, written through a pointer (a static constructor, not found). A greyed text or list box shows dimmed.

**The state's input** (`uistate_input`, `0x39E060`, in phase 5 through the overlay's update): with any UI button pressed (`+0x14C`), the state's `+0x44`, then each of its screens in order (a screen's input `0x39D2A8` is its root's; screen flag bit 0, set at first) until one takes it, then `+0x4C`. The UI's input queries (the input object `0x46CE10`, actions from `INPUT.MAP`): `+0x14(i)` the directions `UIUp`, `UIDown`, `UILeft`, `UIRight` (0x72–0x75) and the right stick's (4–7), which repeat while held (the first tick, 24 later, then every 12); `+0x24` `UISelect`, `+0x2C` `UINext` (Cross or Start), `+0x34` `UIPrevious` (Triangle), `+0x3C` `UIOption` (Square), `+0x44` `UIMisc` (Circle).

**The stack's phases precisely** (`uistack_step`, `0x39E800`, each active state, front first, the next one taken before): 2 setup (`+0x24`), phase 4, screens ticked, then as phase 4 at once; 4 the transition in (`+0x3C` with bit 4) → phase 3 when it says done, bit 4 cleared, screens ticked; 3 (bit 4: the transition in again) start (`+0x34`), phase 5, screens ticked; 5 update (`+0x64`), screens ticked; 6 the transition out (`+0x54`) → phase 7 when done, bit 4 set, screens ticked; 7 end (`+0x5C`), exit (`+0x2C`), phase 8, inactive, not drawn; destroyed with bit 7; then with no state active the first waiting (phase 1), else the first closed (phase 8), is **set up again** (`0x39E5E0`: phase 2, drawn, entering again, active). It returns whether a state closed and none was set up; `uistack_tick` then steps again. `uistack_push` (`0x39EE70`): with nothing active the new state is active in phase 2; else a running top goes to phase 7 (kept unless asked) and the new one waits in front. `ov_open` makes every overlay in phase 1 and pushes it. A screen loaded again for a state (`ui_screen_load` makes a new one each call, `0x39E2A8` appends it) joins the old: both tick and draw, input reaches the old first, and the base start (`0x39E010`) activates the first screen's root only.

## Fonts

The UI's fonts (`UI Font`, 0x84 bytes; the `.SFN` files, [docs/formats/sfn.md](../formats/sfn.md)), read 2026-10-08 for the HUD:

| Field | |
|---|---|
| `+0x00`, `+0x04` | the glyph count, the glyphs (12 bytes each, as in the file; the advance read signed) |
| `+0x08` | the glyph a missing code takes: code 0xAC's, else none |
| `+0x0C`, `+0x10` | the first code and the last of the consecutive run from it |
| `+0x14` | the lowest glyph bottom (height + top over the glyphs): the line height the HUD stacks lines and sizes the clock by |
| `+0x18`, `+0x1C` | the file's offset (bytes 0x10, 0x11), times the scale, added where a string is drawn |
| `+0x20`, `+0x24` | 1 / the atlas's width, 1 / its height rounded up to a power of two above it |
| `+0x28`, `+0x2C` | **the drop shadow's offset** (0 at first; the HUD sets (2, 2) at the start of each draw) |
| `+0x30`, `+0x34` | the base scale (1); `+0x38`, `+0x3C` the scale drawn at (callers set base × theirs) |
| `+0x40`–`+0x4C` | the text's colour, A, R, G, B; `+0x50`–`+0x5C` the shadow's (1, 0, 0, 0: opaque black) |
| `+0x60` | the atlas's texture |

`font_new` (`0x391138`) sets those defaults and loads; `font_load_glyphs` (`0x3912D8`) copies the glyphs, finds the run (each glyph whose code is the run's last + 1 extends it), keeps code 0xAC's as the default, gives code 0xA0 the last space's metrics, and takes the line height; `font_upload_atlas` (`0x391598`) uploads the 4-bit atlas with its own palette: grey 0x80 (the GS's 1.0) and alpha i × 128 / 15 (integer) for coverage i.

**Looking a glyph up** (`font_measure`, `gfx_draw_glyphs`, `font_wrap`, each by itself): a byte below the first code has none (skipped, no advance); within the run it's found by index; above it, by a binary search of the glyphs from the run's last on, else the default.

**Measuring** (`font_measure`, `0x391B00(sx, sy, font, text, box, to_advance)`): from a pen at 0, each glyph widens the box to its ink: left min(pen + left·sx), top min(top·sy), bottom max((top + height)·sy), right max(pen + (left + width)·sx) (with `to_advance`, pen + advance·sx); the pen moves by advance·sx. Then right += left and bottom += top (the R5900's `max.s`/`min.s`; both start at 0), and the shadow's offset is added on its side (a negative one moves the left or top edge instead). It returns the width (`box[2]`). **Kerning is never read.**

**Drawing** (`font_draw`, `0x391800(x, y, font, text)`): the origin offset × the scale added; with a shadow offset other than (0, 0), the string is first drawn at (x, y) + the offset in the shadow colour, one render layer down (not below 0), then in the text colour at the layer set. `gfx_draw_glyphs` (`0x378348`, the graphics manager's vtable `+0x284`) emits one sprite per glyph: in 2D, from (pen + left·sx, y + top·sy), its size × the scale, the pen moving by advance·sx; **the colour goes to the GS as R, G, B × 204 and A × 128** (quads use × 128 for all four), so text shows at 204/255 of its colour (the atlas being grey 0x80). `font_draw_centred` (`0x392458`) draws at x − width / 2.

**Wrapping** (`font_wrap`, `0x391F80(sx, width, font, text, line, max)`): the width less |shadow x|; the extent grows by each glyph's ink right edge plus the last glyph's advance beyond its ink; at a space, a line already as wide as the width ends after the last word (the last non-space before a space) and the rest starts at the next non-space; a first word that doesn't fit is cut where it overflows; at most `max` − 1 bytes; it returns the rest, or nothing when the text is done.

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

**169 records of 0x24 bytes at `0x4764F0`** (to `0x477CB4`): records 0–79 are the one-player layout, 80–159 the same elements for split screen, 160–168 the race position's pieces, which the position addresses directly (`0x477B70`…) in both. The draw picks the table by the number of views (GameModule `+0x84`'s `+0x10` = 1: `0x4764F0`, else `0x477030`) and addresses an element by its index. Parser: `ssx3_formats::hud_layout`.

| Offset | |
|---|---|
| `+0x00`, `+0x02` | i16 x, y (640 × 480) |
| `+0x04`, `+0x06` | i16 width, height (−1: the texture record's `+0x04`/`+0x08`, which `ui_textures_load` leaves at 1.0, or 0 with no texture; every quad the race HUD draws has its size given) |
| `+0x08`, `+0x0C` | float scale x, y |
| `+0x10`–`+0x1C` | float colour **A, R, G, B** (0–1; vertices take them × 128). `hudlayout_colour` copies them as they are, the order quads and fonts take; `hudlayout_colour_argb` turns them to R, G, B, A |
| `+0x20`, `+0x21` | i8 alignment x, y: −1 left/top, 0 centre, 1 right/bottom (`hud_align_x` `0x21E798`, `hud_align_y` `0x21E7F0`) |
| `+0x22` | the render layer (state word 2 bits 5–9): later layers draw over earlier. The draw sets it before each element; what doesn't set it (the clock, the speedometer, the finish time) draws at the one left set |

The second view mirrors x (640 − x, alignment flipped unless told not to). The indices met in the draw, with the one-player record:

| Index | Record (x, y, size, scale, ARGB, align) | Shows |
|---|---|---|
| 0, 70 | 270,164 / 370,164; 0.6 | texts with flag 0x4000000, one view (70: message 14) |
| 3 | 582,127, 32 × 32 | the meter's sphere (`Sphere`, `hud+0x538`) |
| 2 | 320,80; 0.9; bottom | combo results (messages 38, 48) |
| 4, 5, 6, 7 | 582,392, 50 × 242 (5: 8 × 242, 7: 4 × 242); bottom | the meter: 4 the empty coil, 5 the stem's background, 6 the coil's fill, 7 the stem's fill (red) |
| 8 | 320,120, 164 × 64; top | GO |
| 9–11 | | the countdown's 1, 2, 3 |
| 12 | 320,190, 232 × 28 | `knkd` (message 0x2C) |
| 13, 14 | 320,65 / 320,150; 0.7 | the combo (message 3), "+points" (message 2); the banked pot's and bonus's start (0x27, 0x28) |
| 15, 16 | 320,152, 61 × 29 / 320,100, 40 × 40 | `stylebonus` (message 2); the stars (`hud_draw_stars`) |
| 19, 20 | 320,100; 1.2 / 320,480; 1.2, alpha 0 | the banked points' start (0x25) and where all three fall to |
| 21, 22 | 320,100; 1.2 (22 yellow, (1, 1, 0.8, 0)) | a landing's points (0x23, 0x24) before they fly to the score |
| 17 | 620,20; 1.3; right, top | the score |
| 18 | 320,100; 1.2 | message 1, and messages 46–47 |
| 21 | 320,100; 1.2 | messages 35–36 |
| 23 | 20,20; top left | the records board, "GOAL: %d" |
| 24 | 20,20; top left | the race position's anchor and scale |
| 25 | 20,460; bottom left | the speedometer |
| 26 | 320,20; top | the clock |
| 27, 66 | 320,180, 240 × 41 / 320,190 | time up / finished |
| 28 | 320,110 | the multiplier (message 4) |
| 29 | 320,450, 360 wide; 0.7; yellow; bottom | the trick name (message 0) |
| 30–47 | 558–606,90 and 550–614,68 | the trick level's nine letters, "UBER" below and "SUPER" above (even: the letter's 12 × 18 box, blue; odd: a 14 × 20 frame) |
| 48, 50 | 20,100 / 20,132; 0.7 | challenge goal, count, height |
| 52 | 60,230, 80 × 240; red | the views' widget rectangle (`0x476C40`) |
| 53 | 320,435; 0.8 | RECOVERED! (message 33) |
| 54 | 320,448, 154 × 12 | the recover bar (`hud_draw_recover_bar`; its piece scale set up from this record, `0x476C88`) |
| 55 | 320,435; bottom | the recover bar's hint |
| 76, 78 | 320,190, 132 × 36 / 114 × 36 | `monster trick` (0x32), `Off Limits` (0x33) |
| 56 | 620,20; 1.3; right, top | message 25 |
| 58, 59 | 320,140 | MISSION SUCCESS and the mission's line |
| 61 | 40,400, 50 × 32 | the mail icon |
| 62, 63 | 320,450 / 320,270, 360 wide; 0.7 | message texts 12 and 14 (with a panel behind) |
| 67, 68, 71 | | online: waiting, resuming, time left |
| 74, 75 | 20,65 / 20,78; 0.7 | "OPPONENT" and the gap |
| 79 | 583,408, 24 × 22 | the switch icon (`switch`) |
| 160–165 | 26 × 42 (first), 40 × 42 | each place's digit: first gold (1, 0.8, 0), the rest blue |
| 166, 167, 168 | 40 × 22, 20 × 20, 20 × 20 | the place's suffix, "/" and the rider count |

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
| 0x40 | the race's progress bar (*The progress bar*, below); its draw needs this bit, which `hud_update` copies to gp−0x994 at its end; `hud_draw` calls it unless `0x534530` (networked) and the rider's `+0x87C` are both set with the bit clear |
| 0x80 | "%d/%d" (`0x21F9F8`) |
| 0x4000 | trick names (cleared for a view while messages 0xB or 0x21 show) |
| 0x8000 | the speedometer (`hud_draw_speed`) |
| 0x10000, 0x20000, 0x40000 | the song box, message texts 1 and 2 |
| 0x80000 | the mail icon flashing |
| 0x100000 | the finish displays and trick-message icons |
| 0x200000 | the coil meters |
| 0x400000 | a challenge is running |
| 0x1000000, 0x2000000 | with both, the Uber hint at record 73; the update sets 0x2000000 for a view while message 9 runs with none of 0, 0xB, 0x21 showing |
| 0x4000000 | a text of one view (record 0) |
| 0x10000000 | the switch icon (record 79) |
| 0x8000000 | versus: the opponent's score (two riders, not Multiplayer offline, not a race or time challenge) |

**The HUD option** (bits 30–31 of the options word `0x535010`, the options overlay's `kT_CMNHUDFull`/`kT_CMNHUDMinimal`): 1 makes the update clear `0x07104040` (and 0x8000 unless 0x2000 is set); 2 makes the draw skip each view's trick messages and widgets, the clock and the mail icon (the finish displays, the big messages and the countdown stay). **Once the race is over** (`race_over`) the flags are masked with 0x170000, retaining the song box, message texts and finish/icon bit (0x100000).

### The update (`hud_update`, each tick, also paused)

Source correction (2026-10-10): any big-message id other than none (0x50), including GO, explicitly clears finish/icon bit 0x100000 (`0x1EC1C4`–`0x1EC1E4`). The [countdown and visibility audit](hud-state-audit.md) verifies this rule, race-over mask 0x170000 and the countdown remainder directly in the executable. The port already follows these rules; their former deviation row was incorrect. `0x1F0228` is an interior Uber-hint instruction; `hud_draw` starts at `0x1EC440`.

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
3. **Stop here** if hidden (`+0x3D4`), the hide count is up, or a replay is playing (the `Replay` at GameModule `+0x28`: its first word 1–9; [gameflow.md](gameflow.md)).
4. **Per view:** the finish display (`hud_draw_finished`, `0x21F6A8`: `fini` at layout 66 with the finish time, or the score in points events, below it; `timeup` at layout 27). A "pop" scale when trick message 24 runs: 1 + 0.2·sin(4πp)·(1 − p²). Then, unless minimal, **each trick message slot** of the rider (below), by id. Then the coil meters and their panels (flag 0x200000: `hud_draw_stack_meter` and `hud_draw_panel`), the switch icon and the percent and count widgets (flag 0x10000000), the challenge texts (flags 0x400–0x2000).
5. **The big message:** GO (`go`, layout 8) or MISSION SUCCESS (layout 58, the mission's string at 59), scaled and faded by its progress with the same constants as the countdown (0.6, 0.4, 1.6666666). With none, **the countdown**: while the race object's `+0x1C` (ticks to the start) is positive, the digit n = ceil(ticks / 60) (`nm1w`–`nm3w`) at layout 8 + n. With f = (positive ticks % 60) × 0.016666668 (zero at exact seconds, then wrapping to 59/60 on the next tick), the digit's size is 0.4 + 0.6·f (it shrinks across the second) and its alpha 1 − (f − 0.6)·1.6666666 while f > 0.6 (rising from 1/3), 1, then 10·f while f < 0.1. Online: "kT_OVRCMNWaitPlayer", "kT_OVRCMNResumingGame" with a count, "kT_OVRCMNTimeLeft" with the time.
6. **The clock** (flag 4, not minimal): `hud_draw_clock` at layout 26, in the low-time colour (`0x4C8088`) while the blink is ≥ 0.5.
7. The mail icon (flag 0x80000) at layout 61, alternating two colours every half cycle.

**Trick messages drawn** (read 2026-10-08 from the disassembly; the loop at `0x1ECC88` goes through the slots in their order, ids below 0x34 dispatched by the jump table `0x46E8B0`; p = the slot's time / duration; "the pop" w(x, a) = 1 + sin_table[(int)(x × 12.566371 × 81.48733) & 0x1FF] × a × (1 − x²)). Before the loop, slot 0x18's progress gives the points' pop: w(p, 0.2), −1 none. Who posts each id is in the riding code (`trick_message`, `0x117B88`, and *The trick messages*, below). Ported in `ssx3_hud::draw` (`Hud::draw_message`); colours (ARGB) from the module's static constructor, recovered by running its stores:

| Id | Drawn |
|---|---|
| 0 | the trick's name, wrapped (`fefont`, layout 29), with flag 0x4000 |
| 1 | (flag 0x4000000) the jump's points so far, `hudfont` at layout 18; then its **stars** (`hud_draw_stars`, below) at layout 16, as many as its value (the rating), scaled by w(the view's `+0x70`, 0.2) while that pulse runs |
| 2 | (0x4000000) "+%s" at layout 14 and `stylebonus` at layout 15 (its size × its scale), both × w(p, 0.2) in (1, 0.5, 1, 0.5) (`0x4C8148`) while p < 1, else plain in their records' colours |
| 3 | (0x4000000) **the combo**: while p < 1 the pop w(p, 0.2) and (1, 0.5, 1, 0.5) (`0x4C8128`). With two tricks or more "%dX" of the count at layout 13 scaled (2, 2.4) × the pop, right-aligned and centred (1, 0), raised 1; left of it 4 px, a square the text's height: `cc_bg`, then a layer up the clock by the slot's `+0x10` (0 `cc_100`, 1 `cc_75`, 2 `cc_50`, 3 `cc_25`, else none), both placed (1, 0) in record 13's colour; "+%s" (the pot shown) and above it by its height "Combo", left- and top-aligned at record 13. With one, "+%s" and "Combo" centred (0, −1), and the clock, 2.4 × "Combo"'s height square, right-aligned 16 + half "Combo"'s width left of the record |
| 4 | (0x4000000) "X%s" at layout 28; while p < 1 × w(p, 0.15) in (1, 0, 1, 0) (`0x4C8008`) |
| 5, 6 | a coil meter (layouts 7 and 6) whose colour steps through five at p = 0.35, 0.45, 0.75, 0.85 (blending over 0.05) |
| 7 | **the score** "%d" (its points plus the view's `+0x7C`) at layout 17; while the pop runs, × the pop in (1, 0.327342, 1, 0.353905) (`0x4C7F28`); the records board; "GOAL: %d"; versus: "OPPONENT" (red under −5,000, else by sign) and "+%d" |
| 8 | the level's letters (`hud_draw_pip`, below) |
| 9, 12, 13, 15–24, 26, 27, 34, 45 | nothing (9's colour and pulse are the update's; 0xC, 0xD, 0x10–0x17 are the rotation dial `trick_hud_tick` keeps, never drawn) |
| 10 | (flag 0x200000, the view's `+0x68` running) the letters after those message 8 lit, as many as its value, lit, their frames' width × (2 × `+0x68` − 1), no shadow |
| 11 | the recover bar's fill: kept (with time 0) for after the loop unless RECOVERED! came first |
| 14 | (one view, 0x4000000) its word at layout 70 (`fefont`) |
| 25 | (flag 0x100, which no race sets) the money; not read further |
| 28–32 | keeps "BIG AIR", "LONG RAIL", "LONG PRESS", "LONG PLANT", "LONG GRAB" for after the loop |
| 33 | "RECOVERED!" (`fefont`, layout 53); the recover bar's time = p, its fill 1 |
| 35, 36 | (0x4000000, not flag 0x200) the landing's points, `hudfont` without shadow, **flying** from layout 21 (36: 22) to the score's layout 17 (`hud_draw_text_between` at t = p): from p = 0.20715196 plain, in the records' colours taken between; before, × w(p × 4.827374, 0.2) in (1, 0.327342, 1, 0.353905) (36: (1, 1, 0.061, 0.039), `0x4C7F48`) with alpha × (1 − p). Then the stars of its value centred on the text, × the same pop, alpha 1 − p |
| 37, 39, 40 | (0x4000000) the banked points **falling apart**: from layout 19 (39: 13, 40: 14) to layout 20 (320,480, alpha 0): the text's width w measured at `hudfont`'s scale as the last draw left it; each end placed by its record's alignment for a (w, 0) box; the place taken between by p², the colour and the scale by p; at the source's layer; drawn by `hud_draw_text_scatter`, no shadow |
| 38 | (0x4000000, not 0x200) the combo's end: the pot from layout 2 to layout 17 (`hud_draw_text_between`, colour given: alpha × (1 − p)) in record 2's colour, or × w(p × 3.3333333, 0.2) in (1, 0.5, 1, 0.5) (`0x4C8168`) while p < 0.3; then while p < 0.6 "%dX Combo" of the count at layout 2 raised by the pot's height, same scale and colour, its alpha × (1 − (p − 0.3) × 3.3333333) past 0.3. No shadow |
| 41, 42 | (flag 4, no big message) an icon and a time (`hud_draw_time`), popping w(2p, 0.1) to p = 0.5 |
| 43 | an icon and "+%d" |
| 44, 50, 51 | (flag 0x100000) icons, when the view's `+0x88` is 6, 5, 4: `knkd` at layout 12, `monster trick` at 76, `Off Limits` at 78 (each its record's size and scale) |
| 46, 47 | a localised string, layout 18 |
| 48 | as 38 with flag 0x200 and the money's text (`fe_format_money`) |
| 49 | (0x100000, `+0x88` 3) "Collect +%s" (layout 1) |

**After the loop:** a milestone's word kept (one view, flag 0x4000000) in `fefont` at layout 0; then, while the recover bar's time t ≥ 0, `hud_draw_recover_bar` with the fill, scaled w(t × 3.3330898, 0.15003453) while t < 0.30002192, alpha 1, fading by (t − 0.29996312) × 4.9981575 after 0.29996312 and 0 past 0.50003684, its hint shown when no RECOVERED! drew and the view has flag 0x1000000.

**The handlers' helpers** (read 2026-10-08): `hud_draw_text` (`0x1F1B78(hud, font, layout, record, text, view flags, scale, offset, colour, box out, align x, align y)`: the record's scale × `scale`; measured with the shadow; placed by the record's alignment or the given ones (0x7F: the record's); moved by `offset`; the colour given or the record's; the box out is (left, top, width, height)). `hud_draw_text_between` (`0x1F1E70(t, hud, font, layout, record a, record b, text, view flags, scale, offset, colour, box out, align x, align y)`): measured at the font's own scale; placed at each record by its scale × `scale`; the place and the scale taken between by t; the colour given with its alpha × (1 − t), or the records' colours taken between; **at record 26's layer** (it reads `layout+0x3CA`). `hud_draw_text_scatter` (`0x1F14F8(p, x, y, hud, text, font)`): character i of n, k = i − n/2 (1 for 0, made positive for the left half, which then moves left): drawn at (x + p × ±((k × (c & 0xF)) << 2 & 0x7F), y − p × ((10k × ((c & 0x7F) >> 1)) & 0x7F)); the pen moves by its glyph's left + width × the font's scale. It leaves the font at the scale the caller set. `hud_draw_stars` (`0x21F380(alpha, hud, layout, count, view flags, centre, scale)`): count `ptstar` at layout 16's size (40 × 40), its scale × `scale`, 2 px apart, the row placed by the record or centred on `centre`, at its layer, in the count's colour (`0x4C7F68` + 0x20 per star: (1, 1, 0.799998, 0), (1, 0.958984, 0.614379, 0), (1, 0.928515, 0.339984, 0), (1, 0.873825, 0.249317, 0.017578), (1, 0.784374, 0.061328, 0.039453)) with alpha × `alpha`. `hud_draw_recover_bar` (`0x21D9E8(fill, alpha, hud, layout, counts, view flags, hint, scale)`): the hint (`hud+0x6AC`, or `+0x7F8` when `0x147618` says so of the view's rider) at layout 55 by `0x1E95E8`; record 54 × `scale` placed by its alignment; `square NML` (texture record 18, or 19 with that answer) 20 px square at its left, centred on its height; 3 px on, the left cap (`Wipeout Bar Cap`, 9 px × the counts' scale), the middle (`Wipeout Bar Mid`) when the counts have one, the right cap mirrored, all white with alpha × 128 × `alpha`; a layer up, with fill > 0, the fill 3 px inside them, (width − 6) × fill, by `hud_draw_box` in (1, 1, 0, 0) (`0x4C8068`). `hud_setup` sets the counts for records 54 and 134 (`hud+0x54C`, `+0x550`): with the room past the button (the width − 23) under 18, no middle and the caps' scale room / 18, else a middle and scale 1. `hud_draw_box` (`0x1F1380(hud, pos, size, scale, colour)`): an untextured quad (page 0xFFFF), its colour × 255 and alpha × 128.

**The view's icon** (`+0x88`, `hud_update`, with flag 0x100000 and the rider not finished): with the clock flag and message 0x29, 0x2A or 0x2B showing, 0x100000 is cleared for the view; otherwise 4 while message 0x33 shows, else 5 while 0x32 does (with the names flag 0x4000), else 6 while 0x2C does. Message 0x31 sets flag 0x80, clears `0x08400031` and makes it 3. Messages 0xB or 0x21 clear the names (0x4000). **The pulses:** message 10 showing, `+0x68` starts at 0.5 and goes round 0–1 by 0.087916344 a tick (−1 when not); message 1 showing, `+0x70` (once running) rises by 0.020833334 a tick to 1, then −1, and restarts at 0 whenever its value (the stars) changes from the one kept at `+0x6C` (−1 when not showing). Messages 0x1A and 0x1B starting (p = 0) start the big messages 8 (GO) and 0x3A, and 0x1B sets flag 0x400000. **The hint flag** 0x1000000 is cleared for a view when `profile_hint_seen` (`0x145E68`: the character's save record, `0x4A66A8` + profile × 0x9B50 + character × 0xF88, its word `+0xACC` tested against `0x18924C` or `0x21A490`, `0x45A3E0`) says so; a new profile has them clear.

**The drawing helpers:** `hud_draw_text` (`0x1F1B78`: a text at a layout record, measured, aligned, in the record's colour and layer), `hud_draw_text_wrapped` (`0x1F2AE8`: wrapped to the record's width, lines stacked by its vertical alignment), `hud_draw_quad` (`0x1F11D8`: a textured quad), `hud_draw_stack_meter` (`0x21D1E8`: a vertical meter built from a piece set, a 23 px bottom, n stacked 23 px pieces, a 31 px top, filled from the bottom with the partial piece's UV cut), `hud_draw_panel` (`0x21E828`: a box in three pieces with 36 px caps when wider than 72, pulsing), `hud_draw_clock`/`hud_draw_time` (`0x1F1708`, `0x1F1888`: two-digit fields "%02d" with fixed cells, the separator between, a narrow `1` shifted to sit centred, an optional sign and ".%02d"), `hud_glyph_text_layout` (`0x1E92F0`: a UTF-16 text whose `@name` words become button glyphs).

### The race's elements in detail (read 2026-10-08)

A race's flags are `0x1530C047`: the position, the score, the clock, the progress bar, trick names, the speedometer, the finish displays, the meter, the switch icon and the one-view text; with more than one rider the records and goal go. Ported in `ssx3_hud` (`crates/ssx3-hud`).

**The update's parts.** The big message's progress rises 1/60 a tick, held at 1 for a tick, then the id goes back to 0x50: GO shows from 1/60 to 1 (61 ticks); message 6 sets id 8 and progress 0. **The clock** (counting up) is (int)(ticks × 0.016666668) seconds split into hours, minutes, seconds; the low-time blink is −1. **The position** (flag 1, by `Rider+0xEC`): the view's last place (`+0x44`, −1 none); while one is kept, its flash (`+0x48`, −1 none) steps 0.14841716 a tick (0.026456889 when now first) to 1, then −1; a changed place restarts it at 0; first place keeps a pulse (`+0x4C`) running 0 to 2 by 0.026782159 a tick, any other place −1. Without flag 1 all three go to −1. **The trick level** (message 9): the view's colour (`+0x54`) by the message's value (the level, at most 11): below 5 `0x4C7E28` (1, 1, 0.797643, 0), below 10 `0x4C7E48` (1, 0.922267, 0.341797, 0), 10 `0x4C7E68` (1, 0.784764, 0.060547, 0.040625), above `0x4C7E88` (1, 0.8, 0.45, 1), ARGB, filled in by the module's static constructor; its pulse (`+0x64`) starts at 1 and runs to 2 (wrapping) by 0.033333335 / ((1 − p) × 0.9104144 + 0.02997256) a tick, p the message's gauge, so it quickens as the timer runs out; at p = 1, −1 (and the Uber hint swaps L1 and R1). A view whose rider is over the line (finish timer ≥ 0, outside free ride) gets `+0x88` = 1 (2 when `Rider+0x480`, time up) and clears every flag but 0x100000.

**The messages the race shows**, held by `trick_hud_tick` (`0x117FE0`) each tick through `trickmsg_hold` (`0x1171A8`: id, duration −1, time −p so that time / duration is the gauge p, value `+0x0C`, points `+0x14`), each gauge moving toward its target by at most a step a tick (from `0x49B000`):
- 5: min(meter + the jump's points so far (`trick+0x14`, left out with drain mode 3), 1), by 1/60 (the meter alone when first posted); 6: the meter (`Rider+0x2F8`), by 1/60.
- 7: the run score (`trick+0x198`) in its points.
- 8: while the trick level is above 0, min((level − 1) / 9, 1) by 0.0066666673, value min(level, 10) − 1.
- 9: while the level's timer runs (posted at 0 when it starts), 1 − timer × 0.05 by 1/60, value min(level, 11); gone once it reads 1 with the timer at 0.
- 0: the trick's name (`trick_name_message`, `0x118FF8`, from `trick_piece_end` and `trick_sequence_end`): `trick_name_spell`'s words for 3 s.

**The draw, per view, in order:** the finish display; message 24's pop scale (1 + 0.2·sin(4πp)·(1 − p²)); the messages in their records' order: 0 the name (`hud_draw_text_wrapped` with `fefont` at record 29, flag 0x4000); 5 and 6 (flag 0x200000) `hud_draw_stack_meter` at records 7 (piece set 4, `White Stem Fill`, the record's red) and 6 (set 2, `White Coil`), both white (`0x4C7EA8`) while the level's pulse runs, else 6 yellow `0x4C7EC8` (1, 1, 0.798826, 0) to p = 0.35004237, blending to orange `0x4C7EE8` (0.988671, 0.92305, 0.343117, 0) by (p − 0.40003768 + 0.049995296) × 10.000941 below 0.45003298, orange to 0.74995935, to red `0x4C7F08` (1, 0.782812, 0.061719, 0.039844) by (p − 0.79995465 + 0.049995296) × 10.000941 below 0.84994996, red above; the pop scales their width; 7 the score "%d" (`hudfont`, record 17; flags 0x402); 8 the letters lit (below). Then **the meter's frame** (flag 0x200000): the sphere at record 3 (while the level's pulse runs, in the view's colour and its width × the pulse folded to 0–1–0: it spins), a panel round it 17.000978 out each side (scale 1, alpha 0.26035488–0.49998537) a layer under record 5's; the empty coil (record 4, set 0) and the stem's background (record 5, set 1 `Empty Stem BG`, or set 3 `White Stem BG` while the level runs), in the view's colour while it runs, each with its panel (scales (1.5807327, 1.0296714) and (3.895826, 1.1872449)); the letters not lit, dim; the Uber hint. Then **the position** (flag 1, a last place kept), the speedometer (flag 0x8000), **the switch icon** (flag 0x10000000: `switch` at record 79, alpha × 0.2 unless riding switch), the percent and count widgets, the challenge texts.

**The trick level's letters** (`hud_draw_pip`, `0x21ED90(…, i, text scale, box scale, lit, layer up)`): letter i of "UBERSUPER" (`0x46E690`) at record 30 + 2i: its box placed by the record and the text scale, the letter in `hudfont` at the box's top-left, scaled by the text scale × (width, height) / 18 (so 0.667 by 1), at the record's layer + the layer up, no shadow (the callers set the offset to 0); unlit (A, R, G, B) = (0.4, 1, 1, 1), lit the record's blue. A lit letter also draws its frame (record 31 + 2i) with texture record 0, which `hud_setup` doesn't resolve, so nothing; and while the level's pulse runs, a panel 2.4 × the frame larger, alpha × (0.26035488 + 0.23963049 × the pulse folded), a layer down. **Message 8** lights letters 0 to its value − 1, each only once the gauge has reached i / 9; the newest (the gauge between i/9 and (i + 1)/9) pops by 1 + ((i + 1)/9 − p) × 1.8001313 two layers up. The frame's loop draws the rest dim.

**The position** (`hud_draw_position`, `0x21E1F8`): the place's colour from record 160 + place; with the flash running, first place pops (scale 1 + sin_table[(int)(flash × 12.566371 × 81.48733) & 0x1FF] × 0.19963631 × (1 − flash²); the table, `0x5049B8`, is sin(k × 2π/512), `sine_table_fill` `0x392940`), other places fade in (alpha × (0.5 + flash / 2)). Record 24 gives the anchor and the scale: the digit (`nm<place+1>w`, record 160 + place's size) and the suffix (record 166's) side by side placed by record 24's alignment; "/" (record 167, `slash`) at the suffix's bottom-left corner, then the rider count (`nm<riders>w`, record 168) after it, both in their records' white; then the digit and the suffix (`st_w`, `nd_w`, `rd_w`, `th_w` by the place, at most the fourth) placed again with the pop applied. While first place's pulse runs, a panel round each (scale 1.8101751, alpha 0.5–1, a layer under record 24's).

**The speedometer** (`hud_draw_speed`, `0x220108`): the speed is the machine's velocity's length × 0.036 (km/h), × 0.621 more for mph (bit 19 of the options word clear; the word starts at `0x12080000` with the console's screen and language, `0x14F4F8`, so km/h until the game options change it); the unit ("KM/H" or "MPH") in `hudfont` at record 25 (bottom left), the number (rounded) centred over it, scaled 1.3623675 (1.121412 from three digits), raised by half its line height + 14.003287.

**The finish display** (`hud_draw_finished`, `0x21F6A8`): `fini` (texture record 8) at record 66 or `timeup` (2) at record 27, its size × the record's scale; under `fini`, in race events (types 0 and 5), the time from the results (`0x536040`, ticks × 1/60) as "%02d:%02d:%02d", `hudfont` at the record's scale × 1.9075785, white, centred under it (in points events the score).

**The clock** (`hud_draw_time`): the box is (pair × n + (separator + 4) × (n − 1)) wide by the line height (n = 3, or 4 with hundredths), placed by record 26 at its scale; each field "%02d" (hours, minutes, seconds) drawn at its cell's start plus the narrow-1 shift for each 1 in it, the cell (pair + 2) × the scale wide, the separator between (then (separator + 2) × the scale); ".%02d" after with hundredths. The metrics (`hud_setup`, `hudfont` at scale 1): the separator ":" (`'` in French and Spanish, language bits 22–24 of `0x535010` = 1 or 3), the pair "00", the sign "-", the shift (width("00") − width("11")) / 4. In red (`0x4C8088`) while the low-time blink is ≥ 0.5.

**The meter's pieces** (`hud_draw_stack_meter`, `0x21D1E8(p, x scale, y scale, …, record, set, counts, colour, …, box)`): the record's box (× its scale and the two factors) placed by its alignment; from its bottom up a 23-pixel bottom piece, n 23-pixel middles and a 31-pixel top, each × the piece scale, the full width; filled to p (< 1), the piece the fill's edge (y + height × (1 − p)) crosses is cut there, its texture's top moved down in proportion, and nothing above it is drawn. `hud_setup` counts the middles for records 4 and 84 (n = (height − 54) / 23, plus one if (n + 0.5) × 23 is still short; 1 when the room is 23 or less) and the piece scale height / (23n + 54): 8 and 1.0168 for the race's 242. Records 54 and 134 (the crash's recover bar) get their own.

**Panels** (`hud_draw_panel`, `0x21E828(p, sx, sy, a0, a1, …, colour, pos, size)`): `part` (the first of `particle.ssh`'s textures, the graphics manager's `+0xF50`; UV 0–1, `hud_new`) round a box scaled by (sx, sy) about its centre, alpha × (a0 + (a1 − a0) × p folded to 0–1–0); wider than 72, three columns (36-pixel caps on the texture's halves); each column (`0x21EA48`) taller than 72 in three rows likewise.

### The progress bar (flag 0x40, read 2026-10-08)

The vertical bar at the left of a race: a 100 m window of the course round the view's rider, the riders in it as markers by their distance and their side of the line, arrows at its ends for riders beyond, the checkpoints, and the whole race's share done as a red fill and "%d%%" under it. Ported in `ssx3_hud::progress` and `draw.rs`.

**The radar** (`.ssb` kind 21, one per race location; [world.md](../formats/world.md) §2): `radar_load` (`0x210618`, from `chunkresolve_block_loaded`) keeps the block at gp−0x9A0, its nodes at gp−0x99C, its checkpoints at gp−0x998, then `progress_reset` (`0x210940`) marks every rider record placed, zeroes the rest and sets gp−0x990 (nothing is drawn while it's set); `radar_unload` (`0x210650`) clears the pointers.

**The riders' records** (`0x4C85C8`, six of 24 bytes, by the rider's index in the race, `race+0x28`): `+0x00` placed, `+0x04` the node at or behind its distance, `+0x08` its distance along the radar, `+0x0C` its side, `+0x10` its side less the view's rider's as drawn, `+0x14` that set. `rider_place` marks its rider placed (`0x2105F8`, from `0x11DD08`), so a respawn or a teleport jumps rather than slides.

**Each tick** (`progress_tick`, `0x20ED68`, at the very end of `hud_update`, so not while paused), with a radar loaded, for each rider of the race (`race+0x78`), `progress_rider_update` (`0x210660`): the distance is the radar's length less the rider's distance to the finish (`Rider+0x4D0`, `0x113128`), moved at most 138.8889 cm (`0x49D5C4`) from the last unless placed; at or below 0 it is 0 at node 0; at or past the last node's distance, the radar's length at the last node; else the node is found from the last one, forward past each node at or behind the distance, then back to the last such. The side (`progress_rider_side`, `0x210868`): the rider's position (its interface's `+0x2C`) less the node's point, dotted with the node's normal, in x and y; a placed rider's eased side is unset. Then the placed mark is cleared, and after the loop gp−0x990.

**The widget** (at each view's `+0x08`; built by `0x20EAE8`; `0x20EB98` from `hud_setup` finds the pieces' textures in the overlay engine's texture table (`ui_texture_find`) and the font `fefont` (gp−0x98C) once, then `0x20EC60` lays it out in a rectangle): `hud_setup` places record 52 (60,230, 80 × 240, centred: the box 20,110 to 100,350) by its alignment, its size × its scale. With l = `fefont`'s line height (`+0x14`) × its scale (`+0x34`) × 0.6667 (`0x49D57C`; 30 before the font is found) and a = 12 (piece 4's height): `+0x00` the percent's centre (x + w/2, y + h − l), `+0x08` the top arrow's top (y), `+0x0C` the bottom arrow's top (y + h − l − a), `+0x10` the bar's centre (x + w/2), `+0x14` its top (y + a), `+0x18` its bottom (the bottom arrow's top), `+0x1C` pixels a centimetre ((bottom − y − a) × 0.0001, `0x49D580`: the bar spans 100 m), `+0x20` the rectangle, `+0x30` h × 0.0001, `+0x34` the view's rider last drawn, `+0x38` `0x473E70`.

**The pieces** (`0x4C8658`, eleven of 16 bytes: the name's hash, width, height, the texture record; named and sized by the static constructor `0x212830` at `0x21C2A4`–`0x21C630`): 0 `radarline` (8 × 8, its size unused), 1 `radar1P ply` 43 × 23 (the view's rider), 2 `radar1P encpu` 30 × 18 (an AI rider), 3 `radar1P enply` 24 × 15 (another human: the rider interface's `+0x44`, `Rider+0x874`), 4 `offup` 20 × 12, 5–7 the checkpoints of kinds 0–2, `chkstart`, `chkpt`, `chkstart`, each 40 × 8, 8–10 `radar2P ply` 17 × 24, `radar2P encpu` and `radar2P enply` 14 × 19 (what kinds 3–5 would take; the disc's radars have kinds 0–2).

**The draw** (`hud_draw_progress`, `0x20EDE8(widget, rider)`, from `hud_draw` after the switch icon with one view; `0x20FB88` with two): nothing unless gp−0x990 is clear, the flag copy gp−0x994 set, a rider and a radar. With d the view's rider's distance (its index from its interface's `+0x3C`, `Rider+0x86C`), the window runs from lo = d − 5000 (`0x49D58C`) to hi = lo + 10000 (`0x49D590`).
1. **The sides eased:** each record unset when the view's rider changed (`+0x34`); for each rider of the race, its side less the view's rider's, held to ±2000, set outright when unset, else moved toward it by at most 46.2963 (`0x49D588`, `0x49D584`), then marked set. The game draws once a tick, so the port eases with each tick's update.
2. A render state pushed (the default `0x500E20`, 2D).
3. **The percent:** "%d%%" (`0x4A2010`) of (int)(d / length × 100 + 0.5) in `fefont` at its scale × 0.6667 (`0x49D594`), white (1, 1, 1, 1), its shadow (2, 2) opaque black, layer 10, centred on `+0x00` (`font_draw_centred`).
4. **The arrows:** each rider outside [lo, hi] gets `offup` at layer 10, white, 20 × 12, centred across on the bar's centre less its eased side × 0.005 (`0x49D598`): one ahead (beyond hi) with its top at `+0x08`, the texture upright; one behind at `+0x0C`, upside down.
5. **The line:** `radarline` at layer 9, white, 5.499532 (`0x49D59C`) each side of the centre, from the top (`+0x14`, lowered by (hi − length) × the scale where the window runs past the finish) to the bottom (`+0x18`, raised by −lo × the scale where it starts before 0), its texture upside down.
6. **The fill:** untextured (page 0xFFFF), red (vertex colours R, G, B, A = 0x80, 0, 0, 0x80), layer 10, 2.749766 (`0x49D5A0`) each side, from the line's bottom up by (top − bottom) × d / length.
7. **The markers:** the window widened by 20 px each end (20 / the scale); each rider in it at y = `+0x18` − (its distance − lo) × the scale: the view's rider, piece 1 at the centre, layer 12; another, at the centre less its eased side × 0.005 (`0x49D5A4`), piece 3 at layer 13 for a human, piece 2 at layer 14 for an AI; each its piece's size centred there, white, cut at the bar's unmoved top and bottom (`+0x14`, `+0x18`) with its texture's v cut in proportion (the top first: v0 = v1 + (v0 − v1) × (bottom edge − top) / height).
8. **The checkpoints** (when the radar has any): each in the widened window, kind 1 skipped when bit 9 of `0x5302D0` and the mode object's `+0x88` (a time limit) are both set, gets its piece (5 + kind) centred on the bar at its distance, layer 11, cut the same way.
9. The render state popped; `+0x34` = the view's rider.

### HUD messages (`hud_message`, `+0xC4`)

| Message | Does |
|---|---|
| 0, 1 | hidden (`+0x3D4` = 1), shown (0): sent by the NIS players as a cinematic starts and stops (`0x2760B0`, `0x276590`, [nis.md](nis.md)); while hidden the draw stops where the hide count stops it, and `hud_update` skips the mail icon's flash (`0x1EB738`). Ported: `Hud::hidden` |
| 2, 3, 4 | the hide count: 0, +1, −1 (not below 0). The overlays add one while open: `ov_enter_hide_hud` (`0x20A3C8`, from 29 setups) and `ov_exit` (`0x20A478`, the shared exit) |
| 5 | a song started: when its title is new, the song box starts |
| 6 | GO |
| 7 | reset: big message off, the challenge and mission bits, the message text |
| 8, 9 | the mail flash on (a message arrived: `msgcenter_add`, `0x1E3028`), off |
| 12, 13 | message text 1 set (copied, UTF-16), cleared |
| 14, 15 | message text 2 set, cleared |

### The trick messages (the HUD's queue)

The trick object (`Rider+0x790`) holds the HUD's message slots (read 2026-10-08; ported in `ssx3_hud::feed`): `+0x1B0` the slots (0x9C bytes each; only a human rider's trick object has them, `trick_attach`), `+0x1B4` their count (0x2C), `+0x1B8` a 64-bit set of the ids showing, `+0x1C0` its rebuild flag. A slot: `+0x00` the id (0x34 empty), `+0x04` the duration (−1 held), `+0x08` the time shown (a held slot keeps −p, so time / duration is its progress), `+0x0C` a value, `+0x10` the combo's clock (message 3), `+0x14` the points, `+0x18` the text.

- **Which slot** (`trickmsg_slot`, `0x117A58`): an id below 0x22 its own (slot 0x22 is never used); another the first empty slot from 0x23, else the one with the least progress below 1 (the newest), else none (−1; the caller would write before the block, which can't happen while every shared message is timed).
- **Posting** (`trick_message`, `0x117B88(trick, id, points, value, duration)`; nothing without slots): `trickmsg_fill` (`0x1170A8`) sets the id, the duration, the points, the value, time 0 and the text "%d" of the points (`+0x10` stays). `trick_message_text` (`0x117AE8`, through `trickmsg_fill_text` `0x117048(slot, id, text, value, duration)`): the same with a word for the text and points 0 (the modifiers, the name, "Wrong Way!"). `trickmsg_hold` (`0x1171A8(slot, id, points, value, p)`): an own slot held, duration −1, time −p, text "%d".
- **Clearing** (`trickmsg_clear`, `0x1179E0`): an id below 0x22 its own slot; another every shared slot holding it.
- **The clock** (`trickmsg_tick`, `0x116FB8`, every slot at the end of `trick_tick`, after `trick_hud_tick`): a timed slot gains 1/60 (`gp−0x7B18`) and empties once its duration ≤ its time. Then `trick_tick` zeroes the set and sets `+0x1C0`.
- **Showing** (`trickmsg_active`, `0x117400`, asked only by `hud_update`): with `+0x1C0` set, the ids of the slots are ORed into the set and the flag cleared; then the id's bit. The set is built at the first ask after the tick, from the slots as they are then.

Every post a race makes comes before the slots' clock in the same tick (the riders' state step, the post-step's landing and contacts, then `rider_step_touch_and_tick`'s scripts and `trick_tick`: [main.md](main.md), *The riders' tick*), so a message's first frame shows it a tick along. Posted with an id by `trick_combo_end` (0x26 for 1.5 s and 0x18 for 0.7 s: the pop; then `trick_combo_reset` clears 3), `trick_combo_add` (3 held at 0, its points kept: `0x117638`), `trick_milestone` (0x1C–0x20), `trick_recover_bonus` (0x21), `trick_crash` (0x2D for 1.5 s when the crash was a knock by a rider: `rider_knock` passes it; drawn as nothing), `trick_sequence_end` and `trick_piece_end` (0x32, 0x23, 0x24, 0x18), `trick_sequence_bank` (0x25, 0x27, 0x28), `trick_wrong_way` (`0x11A088`: 0x33 "Wrong Way!" for 1.5 s, from `rider_reset_to_path` with kind 1 or 4), `trick_knockdown` (`0x119400`: 0x2C for 1.5 s on the puncher's object, from `rivalry_punch_crash`, `0x10E468`, which also gives the puncher meter 1 of kind 2), `trick_multiplier` (`0x119448`: 4 held at 0 with the multiplier as its points, when it rises; from the scripts' rider effect 3), `trick_hud_tick` (`0x117FE0`, below), and outside races `0x1194C0`–`0x11A110` (0x1A, 0x1B, 0x29–0x2B, 0x2E–0x31).

**`trick_hud_tick`'s messages** (each tick, in this order; [tricks.md](tricks.md) for its modifier scoring): 1 held with the points so far (`trick_points_so_far`, `0x117948`: scale × accumulator × 10,000 + 5, down to tens) and their rating, when above 0; 0xB held at min(the crash state's recover meter, 1) while down (state 8) unless getting up (phase 3), else cleared; 0x10–0x17 cleared; crouching (2) or in the air (5): the dial 0xD (the D-pad's or prewind's direction / 2π plus 0.03 sin(tick × π/30), eased round by 1/30) and 0xC, and in the air with a rotation turned the dial's eight records 0x10–0x17 (none drawn), then with the D-pad held the modifier (0xE with its word and kind, 0xF with its worth, the bonus `trick+0x1C` + worth × 0.000833333354; a kind other than 0xE's last value holds 2 at 0 with the milestones + the bonus and the bonus), worth 0 clearing 0xF and 0xE; with the D-pad let go 0xE and 0xF stay; in the air without a rotation, or in any other state, 0xC–0xF cleared (crouching they stay); 5, 6, 8 (above); 10 (the letters: with `trick+0x5C`, an Uber under way, or `+0x54`, the Ubers ended, and room under level 10, held with value min(`+0x54` + (`+0x5C` ? 1 : 0), 10 − level) and its gauge eased to value / 9 by 1/60, the trick loop sound started as it appears and stopped as it goes); 9, 7 (above); 3 while showing (its points counted toward the pot by 70 a tick, its progress settling: above 1.0166667 down 1/60, below 0.98333335 up 1/60, else 1; `+0x10` = (int)(the combo timer × 3.2666669), 4 with none); 2 (held at 0 once the milestones + bonus are above 0; then its points and value follow them, its progress settling the same way, or back to 0 when points − value no longer equals the milestones: a new milestone pops it); 0x19 the money; 4 while showing, settling the same way.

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
| 15, 16 | `61toptimes` (`0x1F79A0`), `62reward_list` | top times, rewards |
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

**The pause menu in detail** (read 2026-10-08; ported in `ssx3_hud::overlay`). Its vtable for menu 5 is `0x472978` (`+0x24` `ov_pause5_setup` `0x1F90C8`: the options `[1, 2, 4, 3, 5]` from `0x477DE8`, `+0x110` = 5; `+0x2C` `0x1F8930` exit; `+0x34` `ov_pause_start` `0x1F8608`; `+0x3C` `ov_pause_transition_in` `0x1F8490`, which never says done; `+0x64` `0x1F8770` update; `+0x9C` `ov_pause_event`; `+0xA4` `0x1F8950`: 0 for 6, 0x100 for 8 and 9, else 0x101). **Setup** (`ov_pause_setup`): the id `cOVTemplate_PauseMenu`, the screen `31paus_freeride` with thread 0 as main; **the PDA resident** (`0x20D158`, once, vtable `0x474030`, setup `ov_pda_setup` `0x20A7C0`: the screen `PDATemplate` with thread 0 as main and `bganim1` alongside; its `temperature` text the localised format (`%d°%C`) with −10 − (the game object's `+0x1C` frames / 3600) mod 15 and 'C'; drawn with the residents, after the stack; `0x20D1D8` removes it); `ov_enter_hide_hud`; items "0"–"7": an option's label (the key's string, else the key), the option id in `+0x18`; the rest hidden and passed over; `+0xD4` = 1; `+0xCC` the mail pulse's step (`0x49D52C`); `+0xD8`… each option allowed (all, Give Up not when GameModule `+0x214` is 11; offline with `0x231AA8` false or a pad unplugged, only Return); the menu (`Menu`) selects the item last chosen (gp−0xC88), kept waiting until it activates; the audio paused. **Transition in** (`+0xD4` set): every option icon's group (`"%s group"`, the icons `0x441830`: transport, cont, rstart, opt, radio, hex, …, sess, map, mess) hidden, then each option's shown at (0, 40 × i). **Start**: the items coloured (`+0x5C`) by whether selected and allowed (`0x212830` sets them: selected (1, 1, 1, 1) or (1, 0.65, 0.65, 0.65) when not allowed, else (1, 0, 0, 0) or (1, 0.3, 0.3, 0.3), A, R, G, B), then the base start: the first screen's root activated, so the menu focuses its waiting item. **Events**: focus (unless leaving) the selected colour and, with none playing, the option icon's highlight thread `"%s_S"` alongside (kept at `+0xC4`; it loops), and the help line (`help0`) the help key (labels + 14); focus lost (unless leaving) the plain colour and the kept thread sent to `"%s_R"` (which ends); chosen: not allowed, sound 4; else sound 6, the menu's selection remembered, `trans_out` played alongside (its frame closes the state at once: 0x43, 0x41), `+0xD0` leaving, and the option's action; back: the PDA removed, the game state popped, the top closed, the audio resumed. The handlers find objects and threads on the state's newest screen (`+0xC0`).

**The dialog** (ids 23–28 and 38, vtable `0x474610` for 23; `ov_yesno_setup` `0x20D380`): `87yndialog` with thread 0, `ov_enter_hide_hud`, `yes` the value 0 and `no` 1, `title_quit` the question by kind (0 `kT_OVRCMNRestartEvent`, 1 `kT_OVRCMNQuitGame` with `title_quitchallenge` hidden, 2 `kT_OVRCMNRestartChal`, 3 `kT_OVRCMNQuitChal`, 4 `kT_CMNQuitEventQues`, 5 `kT_CMNGiveUp`, 6 `kT_CMNSaveBeforeQuit`, else `kT_OVRCMNQuitComp`); as its objects are made (`+0x94`, `0x20D538`), `Menu0000` selects No (Yes for kind 6). Start the base's; `+0x64` `ov_update`; `+0xA4` `0x20D5B0` (0x100 for 8 and 9, else 0x101). Opening it from the pause menu pushes it: the menu, running, closes (phase 7, kept), so its exit lowers the hide count, and the dialog sets up. Closing the dialog on No sets the menu up again: its setup runs a second time on a new screen, so the state then has two screens (the first, still active, takes the input; the new one, drawn over it, keeps its first look), and the game stays paused.

### The yes/no dialogs (`ov_yesno_event`, `0x20D5D8`)

No closes the dialog (back too, playing `TransitionOut`), except kind 6, where No leaves without saving: `race_leave(…, 0)`. Yes, by kind:
- 0 **Restart** (23): outside the peak challenges, from the pause menu the race restarts in place (`0x230298`), else the race ends and the GameModule goes to state 13 (`0x231240`); for a peak challenge the race ends, the matching event is set up again (14, 15 or 16) and **`race_leave(…, 1)`** loads it.
- 1 **Quit to Main** (24): the race ends; in World Circuit dialog 38 (save?) follows, else **`race_leave(…, 0)`**.
- 2 restart the challenge (25): opens 29. 3 quit the challenge (26): the script manager's abort (`0x30B480`). 4 quit the competition (27): free ride is set up on the spot (type 12, kind 4), the player put back on the mountain. 5 **Give Up** (28): the player's rider gives up (`0x1253D0`). 6 (38): the profile save (`0x2110D0`).

### After an overlay closes (`ov_after_close`, `0x20CD40`)

Run by `ov_flow_tick` (below) when gp−0x9F4 is 1, which an overlay's choice sets. With gp−0x9F4 cleared, by the first active overlay's id (`uistack_first_active`, `0x39F5D8`) and the choice its menu left (gp−0x9F0): the pre-race screens (8, 9, 0x14, 0x15) set gp−0x9F4 = 2 (not gp−0xA14, as read before: the state's flag next tick); the standings (10, 11) go on to: 1 Next Heat (the replay ended, state 13 at once), 2 Go To Map (gp−0x9F4 = 4), 3 Next Event (the replay ended, gp−0xB5C = 1, the transport map 0x21), 4 the multiplayer standings (0x23), 5 Restart (gp−0x9E8 = 0, dialog 23), 6 Replay (the replay ended, the replay menu 17, the replay started), 7 Records (gp−0x9F0 = 1, the top times 15), 8 Quit (dialog 24; online: `gamecomm_local_quit` and `race_leave(…, 0)` at once); any other choice falls into the top times' case: the top times (15) to the replay save (19, when gp−0x9F0 is 0x13) or the rewards when there are any (`0x158FA0` > 0 or the Reward interface's `+0x10`), else the next screen for the event type (`ov_results_screen`, `0x20A8F8`: types 6–11 the peak challenge's results 0x16; types 0, 4, 5, or heat 3, the final standings 11; else 10); the rewards (16) to that next screen; the peak challenge's results (22) to the restart (5) or quit (8) dialogs, or with 2 the replay ended and gp−0x9F4 = 4.

**`ov_flow_tick`** (`0x20D018`, the GameModule's tick before the UI, [gameflow.md](gameflow.md)): by gp−0x9F4: 1 `ov_after_close`; 2 cleared, the replay ended, **the current state's `+0x08` = 1** (what states 2 and 7 wait on), and online with the pre-race screen up in state 2, the back end's network interface asked and the stack closed; 3 cleared, the PDA removed (`0x20D1D8`), every overlay closed (`uistack_close_all`, `0x39F390`: each state on the stack made active, destroyed when closed, and put in phase 7); 4 cleared, state 14 with parameter 2 asked.

**The finish screen** (`ov_finish_setup`, `0x1E7BF8`, id 12, vtable `0x473A40`; `ov_open` gives it `+0xA0` = 1 and the hash of `finishov` as its id): screen `finishov` with thread 0; `ov_enter_hide_hud`; `+0x9C` (a float) 0; `Menu0000`'s flag 8 (no move sound); `firstrun`–`finalrun` hidden (id 13 shows them, for trick events); in `pointstotal` the player's time: its result (`0x536040`) × 1/60 (gp−0x5790) truncated to whole seconds, formatted (`ov_time_text`, `0x20A1F0`: by the options' language, bits 22–24, 0 and 2 "%02.0f:%02.0f" of the minutes and seconds, 1 and 3 `%02.0f'%02.0f"`); `place1`–`place6` not drawn but the player's place's (`0x536130`); each medal (`platinum`, `gold`, `silver`, `bronze`) shown when the Reward interface's `+0x14` is its number (0–3) and the heat (the `GameModeMan`'s `+0x00`) is 3 or the event type 4 (gp−0xFB4 = 1 when platinum shows); `new_record` drawn when the Score interface's `+0x18` or `+0x1C` ≥ 0; in Multiplayer, with the player's rider out (`Rider+0x480`) or in the time challenges (types 6–8), `screendata` and the 3D rider view `3D Ov` hidden, else `fe_sound(14)`. The Reward interface's `+0x14` is −1 from each event's start (`reward_event_start`, `0x158EA0`, from state 10) and set only in World Circuit (`score_event_finished`, `0x154F58`, through `reward_event_result`), so outside it no medal shows. Its update (`ov_finish_update`, `0x1E80E0`): `ov_update`, then `+0x9C` += 1/60 (`0x49D2E4`); once `+0xA0` is set and `+0x9C` ≥ 3 (1 when the player's rider is out), every overlay closed and `gamestate_go_next` (`0x231310`). Its element events (`ov_finish_event`, `0x1E81A8`): chosen with `+0xA0` set, the same. Its answers (`0x1E81F8`): 6 → 0x101 with `+0xA0` set, else 0. Its message (`+0xC4`, `0x1E8218`): 0 clears `+0xA0`, 1 sets it. Its threads: frame 0 places everything transparent, frame 20 fades it in, frame 45 runs the state (0x42); the unnamed item's chosen thread (frame 55) leaves (0x43) and closes at 60. Who opens it: `ov_open_finish` (`0x20CCA8`, from the finish state's timer): kind 0, or Multiplayer, 12; kinds 1–3 and 6, 13; free ride (4) gp−0x9F4 = 2; else 12.

### The race's screens in detail (read 2026-10-09)

Ported in `ssx3_hud::overlay` (the screens) and `ssx3_hud::flow` (the states, `ov_flow_tick`, `ov_after_close`); the game's side in `crate::hud`. Every overlay's `+0x4C` is 0 from `ov_open`, and its `+0xCC` (`0x21C748`) returns it, so no pause while one is up.

**Before the race** (id 8, vtable `0x472490`; `ov_prerace_setup` `0x1FB700`): `40race_pre` with thread 0 as the state's screen (`+0x40`), then `OV_darkblue` with thread 0 (the dark blue panel, its vectors animated); **`ov_one_option`** (`0x20D220`): `ov_enter_hide_hud`, `overlayMenu`'s flag 8, `overlayOpt0` labelled with option gp−0x890 (0, never written: `kT_CMNContinue`, from the label table `0x441910`: 0 Continue, 1 Next Heat, 2 Go To Map, 3 Next Event, 4 Continue, 5 Restart, 6 Replay, 7 Records, 8 Quit) and that option in `+0x18`, `overlayOpt1`–`4` hidden and passed over. Then `track_event` the event's name (`0x144BF0`: the events table's, `0x43D554` + event × 100) and the localised `kT_cmnRaceCaps`, "%s - %s"; `tab_qualifier`, `tab_semifinal`, `tab_final` hidden, and in World Circuit the heat's shown (0–1, 2, 3) and `title` hidden, else `title` `kT_CMNStateMultiPlay` (Multiplayer) or `kT_CMNStateQuickPlay`; `objTextLine1` by the heat: 1 `kT_CMNRaceTop3SemiFinal`, 2 `kT_OVRRaceObjectives20`, else `kT_OVRRaceObjectives15`; `rider1`–`rider6`: for each slot below the riders' count (the riders' manager's `+0x78`) the name of its character (`char_first_name`, `0x14EEC8(…, the GameModeMan's +0x18[slot], +0x40[slot])`: the second value 10–29 one of the 8-byte names at `0x43F638` (Brodi, Eddie, JP, …), else `charDB`'s first name, `0x530390` + character × 0x88; in Multiplayer the two players' "%s (%s)" with their names), the rest not drawn; `topTime` the event's record (`score_record_value`, `0x1551A0`: the first value of its records row, `records_row`) formatted; `fe_sound(14)`, `0x2A2EE8`. Start (`ov_prerace_start`, `0x1FBC20`): the base start, then the player's line (`rider` and its slot + 1; in Multiplayer the second player's too) pulses (`ov_pulse_line`, `0x20A738`: the anim whose id is the hash of `@TextPulseWhiteOrange`, put on back and forth, mode 3); online the session's timer 1,200. Update (`ov_prerace_update`, `0x1FBD28`): `ov_update`, then online, once the session's timer is 0, gp−0x9F4 = 1. Element events (`0x20D360`, not a Ghidra function): chosen → gp−0x9F4 = 1. Answers (`0x20D350`): 6 → 0x101, else 0. Its threads: frame 30 runs the state (0x42); `overlayOpt0`'s chosen thread (`TransitionOut`, frame 40) leaves (0x43) and closes the state at 65.

**The standings** (id 11, vtable `0x473BF0`; `ov_standings_setup` `0x1E66B0`): `43final_standings` with thread 0 (`+0x40`), `OV_darkblue` with thread 0, `ov_enter_hide_hud`, `+0x9C` = 1. As its objects are made (`ov_standings_object`, `0x1E75A0`, `+0x94`): in Quick Play `overlayMenu` selects item 1 (waiting until it activates). Its transition in (`ov_standings_fill`, `0x1E6760`) fills it once (`+0x9C` cleared) and never says done: a challenge (kinds 5, 6), or a trick event in Multiplayer, shows `screenData` at y 200; `track_event` the event's name and the kind's word (0 and 5 `kT_cmnRaceCaps`, 1 `kT_cmnSlopeCaps`, 2 `kT_cmnBigAirCaps`, 3 `kT_cmnPipeCaps`), kind 6 "%s - Jam"; `title`: Multiplayer `kT_OVRCMNMultiPlayResults`, Quick Play `kT_OVRCMNQuickPlayResults`, World Circuit a race by its heat (1 `kT_OVRQualifierResults`, 2 `kT_OVRSemiFinalResults`, 3 `kT_OVRFinalResults`), a challenge `kT_TITLERivalChallenge`, else `kT_OVRFinalResults`; `finalScoreTime` `kT_OVRCMNTime` (kinds 0, 5) or `kT_OVRCMNScore`; the lines: 2 for a challenge, the riders' count for a race, else 6 (2 in Multiplayer); line i (1–6): `rider<i>` the name of the rider at that place (`0x536108`), `timePoints<i>` its time (kinds 0, 5: `0x536040` × 1/60, gp−0x5794, truncated, formatted) or "%d" its score, but "DNF" on the player's line when its DNF mark (`0x5360A8`) is set; past the count `rider<i>`, `timePoints<i>`, `rank<i>` hidden. The options from `0x46E288` (2, 5, 6, 7, 8) and the help line `helptext`: a challenge `kT_HELPCongratWonChal` (won) or `kT_OVRHELPSorryLose`; a race in heats 1–2: in the first three option 0 becomes 1 (Next Heat) with `kT_OVRCongratGoToSemi` (heat 1) or `kT_OVRRaceObjectives7`, else `kT_OVRCMNSorryGetThirdSemi` or `kT_OVRCMNSorryGetThird`; else with platinum shown at the finish (gp−0xFB4) `kT_OVRCongratulationsPlatinum`, else by place `…Gold`, `…Silver`, `…Bronze`, else `kT_OVRHELPSorryLose`; Quick Play's option 0 becomes 3 (Next Event); a DNF line outside Quick Play and Multiplayer, 2. The medals: `gold`, `silver`, `bronze` hidden, then (unless, outside Multiplayer, a challenge isn't won) in the final heat or a challenge the place's shown, World Circuit's gold with platinum's picture when platinum showed (`0x399280`). The items `overlayOpt0`–`4` (offline) each its option's label and the option in `+0x18`; item 0's label `kT_OVRCMNFinalRound` when its option is 1 and the `GameModeMan`'s `+0x70` is 3; online only item 0, option 8. Start (`ov_standings_start`, `0x1E7618`): the base start, the player's `rider<place+1>` and `timePoints<place+1>` pulse (both players' in Multiplayer's trick events), online the chat's lines, `fe_sound(14)`. Update (`ov_standings_update`, `0x1E7970`): `ov_update`, then online the chat and the session's timer (at 0, gp−0x9F0 = 8, gp−0x9F4 = 1). Input (`ov_standings_input`, `+0x44`, `0x1E7AF0`): with `overlayMenu` on Replay (2) the replay's camera by the pad's button (`0x26F5C0`); online a chat key opens 0x28. Element events (`0x1E7BD0`): chosen → gp−0x9F4 = 1 and gp−0x9F0 = the item's option. Answers (`0x1E7BC0`): 6 → 0x101, else 0. Each item's chosen thread (`TransitionOut`, frame 90) closes the state at frame 100 (0x41, kept), so with no other overlay opened it is set up again (the stack's rule), as after a dialog's No.

**The yes/no dialogs** (`ov_yesno_event`, `0x20D5D8`, read in full): every answer plays `TransitionOut` alongside. Yes sets `+0x54` = 1, then by kind: 0, outside the peak challenges (types 6–11): from the pause menu (gp−0x9E8 set) the game state popped (the history's index − 1, the word from `0x4424F0`), gp−0x9F4 = 3, **`race_restart_in_place`** (`0x230298`); from the results the replay ended, `0x238220`, state 13 at once, gp−0x9F4 = 3; for a peak challenge the replay ended (or, from the pause menu, the game state popped), gp−0x9F4 = 3, the setup's event made 14, 15 or 16 (types 6/9, 7/10, 8/11), its kind and type set again, the `GameModeMan` given the type, `race_leave(…, 1)`. 1: the replay ended, `+0x54` = 0, online `gamecomm_local_quit`; World Circuit dialog 38 and the PDA; else `race_leave(…, 0)`. 2: dialog 29. 3: the game state popped, gp−0x9F4 = 3, the script manager's abort (`0x30B480`). 4: the replay ended, gp−0x9F4 = 3, free ride set up (type 12, kind 4), `0x128A10`, the Mission interface's `+0x10` = 1, state 1 with parameter 1, `race_reset`, the player's rider back to its start and still (`rider_reset_to_start`, `rider_reset_motion`). 5: the game state popped, gp−0x9F4 = 3, the player's rider marked DNF (`rider_mark_dnf`). 6: `+0x54` = 0 and the profile save (`0x2110D0`) pushed. No (or back): kinds other than 6 close the top (`uistack_close_top`); kind 6's No is `race_leave(…, 0)` with `+0x54` = 1.

**The restart in place** (`race_restart_in_place`, `0x230298`): `race_reset` (`0x230170`), `gamemode_init_handler` (the event's handler set up again: a Quick Play race, heat 3, seats its rival and AI again), every rider's reward value (`Rider+0x2F8`) cleared, **state 1 with parameter 2 at once**, `audio_race_restart`. **`race_reset`** (`0x230170`, also from the retry state 13 and the dialogs' kind 4): `0x26C7B8` on `+0x34`, `wscriptman_reset`, the objects made since joined to group 1, groups 1 and 8 cleared (`objects_clear`), the riders' manager's `+0xCC` vtable `+0x2C` with 3, `slides_free`, the views' restart (`0x22E7B8`), `world_reset_instance_flags`, `replay_reset`, the NIS's reset (`0x278708`), **`cam_race_start`**, the crowds' reset (`0x229488`), `0x343688` (the 3D crowds), `multiparticles_clear`, the HUD's message 7 (`uistack_find("hud")`'s `+0xC4`), `scripts_start`, `challenges_start`, `audio_race_restart_event`. Then state 1 places the riders on the grid (`gamestate_setup_tick`, [gameflow.md](gameflow.md)), state 2 shows the screen before the race, state 3 counts down.

**The top times** (id 15, vtable `0x473110`, read 2026-10-09; opened by the results after a run entered in the records, and by the standings' Records; [backend.md](backend.md), *Results and medals*, for the records). Its setup (`ov_toptimes_setup`, `0x1F79A0`): `+0xA0` (an item chosen) cleared; `61toptimes` with thread 0 as `+0x40`, then `OV_darkblue` with thread 0; `ov_enter_hide_hud`. As its objects are made (`ov_toptimes_object`, `0x1F7EB0`, `+0x94`): `continue` labelled `kT_CMNContinue`, or `kT_OVRCMNReturn` when gp−0x9F0 is set (the standings' Records sets it to 1), value 0; `saverecords` value 1. Then `track_xxx`: type 5 "%S - Jam" of the event's name; types 6–11 the peak challenge's name (`0x1FD1D8`, not read); else "%S - %s" of the event's name and the kind's word (0 and 5 `kT_cmnRaceCaps`, 1 `kT_cmnSlopeCaps`, 2 `kT_cmnBigAirCaps`, 3 `kT_cmnPipeCaps`, others none). Kinds 0 and 5 show `time`, `top5record` and `helptext01` and hide `points`, `top5scores` and `helptext02`, the other kinds the reverse (and their values as "%d"). `ngca`, `xba` and `ps2x` shown (the screen has only `ps2x`, the PS2's button); with gp−0x9F0 set both help lines hidden. Lines 1–5: `name0<i>` the record's name (`score_record_name`, `0x155278`), `with0<i>` its character's first name (`score_record_character_name`, `0x155200`: `charDB`'s at `0x530390` + character × 0x88), `time0<i>` its value (`score_record_value`, through `ov_time_text` for kinds 0 and 5); then `fe_sound(14)`. No name is asked for: a record takes the player's slot name as the run is entered. Start (`ov_toptimes_start`, `0x1F7F50`): the base start, then with the Score interface's `+0x18` ≥ 0 the line of that rank (`0<n>`, `name0<n>`, `with0<n>`, `time0<n>`, n = rank + 1) pulses (`ov_pulse_line`, `@TextPulseWhiteOrange`), and in Multiplayer `+0x1C`'s line too. Answers (`0x1F8110`, not a Ghidra function): 6 → 0x101, else 0. Element events (`0x1F8120`, not one either): chosen (5) → its `+0xD4` (`ov_toptimes_chosen`, `0x1F8160`): unless `+0xA0` is set, the item's value 0 sets `+0xA0` and gp−0x9F4 = 1 (`ov_after_close` next), 1 sets `+0xA0` and opens 19 (the save). Back does nothing. Its threads: frame 30 fades it in and runs the state (0x42); `continue`'s and `saverecords`' focus frames (40, 45) move the highlight; their chosen and back thread (`TransitionOut`, frame 54) leaves (0x43) and closes the state at 74. After it, `ov_after_close` (above): the save (19) when gp−0x9F0 is 0x13, else the rewards' list when there are any, else the results screen (`ov_results_screen`: the race's final standings, 11).

Ported: the four screens, `ov_one_option`, `ov_flow_tick`, `ov_after_close` (without the map, the multiplayer standings, the replay menu, the replay save and the rewards' list, which the port hasn't: Save Records' 19 opens nothing, so the top times close and come back), `ov_open_event_screen(7)`, the dialogs' kinds 0 and 1, the restart in place and the retry ([deviations](../deviations.md), *The HUD*).

## The message center

`msgcenter_tick` (`0x1E14A0`, from the GameModule's tick): once, `0x1E1338`; then every 600 ticks (10 s) `0x1E1508(1)`: the PDA's foreshadowing messages (`AddForeshadowMessage`). `msgcenter_add` (`0x1E3028`) adds a message (up to 25) and flashes the HUD's mail icon. Not read further.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x397498` | `uilist_destroy_all` | read | Destroys every element of a list (vtable `+0x0C` with 3), then `uilist_reset`. |
| `0x397510` | `uilist_count` | read | The number of elements. |
| `0x397548`, `0x3975B8` | `uilist_dispatch_14`, `uilist_dispatch_1c` | read | Calls each element's vtable `+0x14` (or `+0x1C`) with the argument until one returns non-zero; returns that. |
| `0x397628` | — | read | An ASCII string widened to 16-bit characters. |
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
| `0x398168`–`0x398460` | — | read | The group's methods: load, activation `0x398188`, input `0x3982E8`, draw `0x3983B8`, the thread frame to children `0x398460` (*The screen engine at run time*). |
| `0x3984E8` | `ui_icon_load` | read | The icon's record. |
| `0x3985C8`, `0x3985B0` | `ui_icon_draw`, — | read | The icon's draw; a UV pair swapped. |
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
| `0x39E5E0`, `0x39E6B0`, `0x39F308` | — | skim | The stack's bookkeeping: activate the next, the top. |
| `0x39F5D8`, `0x39F390` | `uistack_first_active`, `uistack_close_all` | read | The first active state on the stack (none: 0); every state on the stack closing (active, destroyed when closed, phase 7). Ported (`ssx3_hud::overlay`). |
| `0x39F680` | `ui_element_new` | read | The element's fields. |
| `0x39F950` | `ui_element_load` | read | The common record header. |
| `0x39FB98` | `ui_element_set_channel` | read | The animation channels. |
| `0x39F818`, `0x39F888` | — | skim | Attach, stop an element's anim. |
| `0x39FE98`, `0x39FF40` | `ui_text_new`, `ui_text_load` | read | The text element. |
| `0x3A07A0`, `0x3A0B50` | `ui_text_set_raw`, `ui_text_set_id` | read, ported | A text by string (split at once, never wrapped), by key (fetched at the next draw). |
| `0x3A0138`, `0x3A0040`, `0x3A0078`, `0x3A0A00` | `ui_text_draw`, —, `ui_text_refresh`, `ui_text_set_lines` | read, ported | The text's draw, its font, its refresh, its lines (*Setting and refreshing a text*). Ported: `ssx3_hud::ui` (`Screen::refresh_text`, `split_lines`, the draw's refresh), but not the 'W' test fill or `+0x74` bit 6's "%s...", which no race screen sets. |
| `0x3A0850` | `ui_text_wrap` | read, ported | The text's wrap (*Setting and refreshing a text*); `ssx3_hud::ui::wrap_text`. |
| `0x3A0688`, `0x3A06E0`, `0x3A07C0` | —, `ui_text_count_lines`, `ui_text_set_ascii` | read | The text's lines freed; counted; a raw string widened and split. |
| `0x3927B0` | `font_glyph_advance` | read | A character's advance in a font (its glyph found as `font_measure` does; the signed byte at `+0x08`, 0 with none), unscaled. |
| `0x1E9A78` | `hud_new` | read | The HUD's constructor. |
| `0x1E9B18` | `hud_setup` | read | Textures, fonts, the meters' pieces and counts, the hint texts. |
| `0x1EA978` | `hud_update` | read | Above. |
| `0x1EC440` | `hud_draw` | partly read | Above: each element's condition, layout and text; the race's elements in full (*The race's elements in detail*); the trick messages' handlers (*Trick messages drawn*) but 25, 41–43, 46, 47 and 49 (not in a race), and the hint glyph text (`0x1E95E8`); the online texts, the mail icon and the widgets marked skim not followed. |
| `0x1EC238` | `hud_message` | read | The HUD's messages. |
| `0x1E9240`, `0x1E9268`, `0x1E92D8`, `0x1E91F0`, `0x1E9218` | `hudlayout_pos`, `hudlayout_size`, `hudlayout_scale`, `hudlayout_colour`, `hudlayout_colour_argb` | read | A layout record's fields (the last turns ARGB into RGBA). |
| `0x1E9528`, `0x1E92F0` | `hud_glyph_text_set`, `hud_glyph_text_layout` | read | A text with button glyphs (read 2026-10-08): set (the text widened to 16 bits, the font, the scale), then laid out: each '@' and the name after it (to a space or the end) a button found by the name's hash in the table at `0x4C8380` (9 words: the name's hash, the texture's, the texture id and its rectangle from the atlas, `hud_setup` `0x1E9B88`; the size from the module's static constructor `0x212830`: cross, square and tri 21 × 20, circle 20 × 20, l1, l2, r1, r2 28 × 16, as `bsl1`… in OV.LUI, square `square NML`, then skip and offup; in OV.LUI's atlas `bsl1` names the L2 picture and `bsl2` the L1, while `bsr1` and `bsr2` are R1 and R2, so the game's "@l1" shows L2), the runs between measured in the font at the font's scale × the text's (`0x391D40`, to their advance before a button), a run following a button starting at its space; the width the runs' and the buttons' widths (the buttons unscaled), the height the larger of the font's line × its scale × the text's and the tallest button, the runs (height − line)/2 down. The hints' texts are the executable's: "UBER TRICK = @l1 + @square" or "@r1" (`gp−0xF20`, which by `rand_clock() & 1` at `hud_setup`, `+0x55C`, flipped each time message 9's progress is exactly 1 in `hud_update`) at `+0x560`, "RECOVER = @square" (`gp−0xF18`) at `+0x6AC` and `+0x7F8` (by the player's controller configuration, `0x147618`, the same text); all in `fefont` at (0.7, 0.7) (`gp+0x1EE0`). Ported: `ssx3_hud` (`glyph_layout`, `glyph_text`). |
| `0x1E9588`, `0x1E95E8` | — | skim, read | "Press X to skip"'s text; **drawing a glyph text** `(text, place, scale, colour, align x, align y)`: the font at its scale × the text's × the draw's, in the colour; the place moved by the width × scale (half at alignment 0, all of it above 0) and the height likewise; each button a quad of its size × the draw's scale centred on the line, its vertex colour the colour × 128, at the layer the last draw left; each run drawn at the pen (`0x391980`) the runs' offset × scale down. Called for the Uber hint (`hud_draw` at `0x1F0280`, with view flags 0x1000000 and 0x2000000, at record 73's place, scale, colour and alignment) and the recover bar's hint (`hud_draw_recover_bar`, record 55's, when its caller asks). |
| `0x1F1140`, `0x21E798`, `0x21E7F0` | `hud_place`, `hud_align_x`, `hud_align_y` | read | A record's place on screen (alignment, mirroring). |
| `0x1F11D8`, `0x1F1B78`, `0x1F2AE8` | `hud_draw_quad`, `hud_draw_text`, `hud_draw_text_wrapped` | read | Above. |
| `0x1F1708`, `0x1F1888` | `hud_draw_clock`, `hud_draw_time` | read | Above. |
| `0x21F6A8` | `hud_draw_finished` | read | Above. |
| `0x21D1E8`, `0x21E828`, `0x21EA48` | `hud_draw_stack_meter`, `hud_draw_panel`, `hud_draw_panel_piece` | read | Above. |
| `0x1F1380`, `0x1F14F8`, `0x1F1E70` | `hud_draw_box`, `hud_draw_text_scatter`, `hud_draw_text_between` | read | *Trick messages drawn*, the handlers' helpers. |
| `0x1F2330`, `0x1F2628`, `0x1F2DF8` | — | skim | Text-and-panel widgets (message texts use `0x1F2DF8`). |
| `0x21E1F8`, `0x21ED90`, `0x220108` | `hud_draw_position`, `hud_draw_pip`, `hud_draw_speed` | read | Above (*The race's elements in detail*). |
| `0x21D9E8`, `0x21F380` | `hud_draw_recover_bar`, `hud_draw_stars` | read | *Trick messages drawn*, the handlers' helpers (the bar's hint, `0x1E95E8`, and `0x147618` not followed). |
| `0x145E68`, `0x152458` | `profile_hint_seen`, `profile_hint_flag` | read | Whether the profile's character has seen hint 1 or 2 (the save record's `+0xACC` against `0x45A3E0`'s masks): clears the hint flag 0x1000000 (*The view's icon*). |
| `0x21F9F8`, `0x21FD80`, `0x2204E8`, `0x220B18` | — | skim | HUD widgets: `0x2204E8` the song box, `0x21F9F8` "%d/%d", `0x220B18` the replay blink; the rest not followed. |
| `0x391138`, `0x3912D8`, `0x391598`, `0x391800`, `0x391B00`, `0x391F80`, `0x392458` | `font_new`, `font_load_glyphs`, `font_upload_atlas`, `font_draw`, `font_measure`, `font_wrap`, `font_draw_centred` | read | *Fonts* (render area). |
| `0x378348` | `gfx_draw_glyphs` | read | *Fonts*: the glyph sprites (the 2D path read; the 3D one projects the same). |
| `0x1171A8`, `0x118FF8` | `trickmsg_hold`, `trick_name_message` | read | *The race's elements in detail*. |
| `0x392940` | `sine_table_fill` | read | The 640-entry table `0x5049B8`: sin(k × 2π/512). |
| `0x20EDE8` | `hud_draw_progress` | read | The race's progress bar (*The progress bar*). |
| `0x20FB88` | — | skim | The same for two views. |
| `0x20EAE8`, `0x20EB98`, `0x20EC60` | — | read | The bar's widget: built; its pieces and font found, then laid out; laid out in a rectangle. |
| `0x20ED68`, `0x210660`, `0x210868` | `progress_tick`, `progress_rider_update`, `progress_rider_side` | read | Each tick: the riders' distances along the radar and their sides. |
| `0x210618`, `0x210940`, `0x210650`, `0x2105F8` | `radar_load`, `progress_reset`, `radar_unload` | read | The radar block kept; the records reset; dropped; a rider placed (`0x2105F8`). |
| `0x20AB98` | `ov_open` | read | Above. |
| `0x20BB00` | — | skim | An unused copy of `ov_open`. |
| `0x20CA58` | `ov_open_pause` | read | Which pause menu. |
| `0x20CC30` | `ov_can_pause` | read | Above. |
| `0x20CBE8` | — | skim | Is the pause menu up. |
| `0x20D018` | `ov_flow_tick` | read, ported | *After an overlay closes*. `ssx3_hud::flow`. |
| `0x20CCA8` | `ov_open_finish` | read, ported | The finish's screen by the kind (*After an overlay closes*). |
| `0x20D220`, `0x20D350`, `0x20D360` | `ov_one_option`, — | read, ported | A results screen's one option; the screen before the race's answers and events (`0x20D350`, `0x20D360` aren't Ghidra functions) (*The race's screens in detail*). |
| `0x20A738`, `0x20A1F0`, `0x20A8F8` | `ov_pulse_line`, `ov_time_text`, `ov_results_screen` | read, ported | An object's anim by name, back and forth; a time in seconds as minutes and seconds by the language; the results' screen by the event type and heat. |
| `0x20D158`, `0x20D1D8`, `0x20A7C0` | —, —, `ov_pda_setup` | read | The PDA resident made, removed, set up. |
| `0x20E948`, `0x20E928`, `0x20A478`, `0x20A3C8` | `ov_update`, `ov_draw`, `ov_exit`, `ov_enter_hide_hud` | read | The overlays' shared methods. |
| `0x1F8F28`, `0x1F8F90`, `0x1F8FF8`, `0x1F9060`, `0x1F90C8`, `0x1F9130` | `ov_pause1_setup` … `ov_pause6_setup` | read | Each menu's options, then `ov_pause_setup`. |
| `0x1F81B0` | `ov_pause_setup` | read | The screen, the items' labels and states, the audio paused. |
| `0x1F8990` | `ov_pause_event` | read | Above. |
| `0x1F8490`, `0x1F8608`, `0x1F8930`, `0x1F8950`, `0x1F8E40` | `ov_pause_transition_in`, `ov_pause_start`, — | read | The pause menu's transition in, start, exit, menu answers, highlight threads. |
| `0x1F8770` | — | skim | The pause menu's update: the "NewMail" pulse, `ov_update`, an online pause. |
| `0x20D380`, `0x20D538`, `0x20D5B0` | `ov_yesno_setup`, — | read | The yes/no dialog's setup, its menu's first selection, its answers. |
| `0x20D5D8` | `ov_yesno_event` | read | Above. |
| `0x20CD40` | `ov_after_close` | read, ported | Above. `ssx3_hud::flow` (without the map, the Multiplayer standings, the replay menu, the replay save and the rewards' list). |
| `0x1E7BF8` | `ov_finish_setup` | read, ported | Above. `ssx3_hud::overlay`. |
| `0x1E80E0`, `0x1E81A8`, `0x1E81F8`, `0x1E8218` | `ov_finish_update`, `ov_finish_event`, — | read, ported | The finish's update, element events, answers and message (*After an overlay closes*). |
| `0x1E8248`, `0x1E8800` | — | skim | The trick events' finish (13). |
| `0x1E66B0`, `0x1E6760`, `0x1E7618`, `0x1E7970`, `0x1E7AF0`, `0x1E75A0`, `0x1E7BD0`, `0x1E7BC0`, `0x1E7968` | `ov_standings_setup`, `ov_standings_fill`, `ov_standings_start`, `ov_standings_update`, `ov_standings_input`, `ov_standings_object`, — | read, ported | The final standings (11): set-up, its lines (the transition in), start, update, input, an object made, element events, answers, end (empty) (*The race's screens in detail*); ported but the online chat, Multiplayer's two players and the replay's camera. |
| `0x1FB700`, `0x1FBC20`, `0x1FBD28`, `0x1FBD10` | `ov_prerace_setup`, `ov_prerace_start`, `ov_prerace_update`, — | read, ported | Before a race (8): set-up, start, update; its end (`0x1FBD10`, 24 bytes) not followed. Ported but online's timer and Multiplayer's names. |
| `0x1E14A0`, `0x1E3028` | `msgcenter_tick`, `msgcenter_add` | read | Above. |
| `0x1F31D0` | `ov_pulse_tick` | read | A phase that runs 0–2 by a step (gp−0x555C), when on. |
| `0x231830` | `gamemodule_pause_wanted` | read | Above (gameflow area). |
| `0x117400`, `0x117A58`, `0x1170A8` | `trickmsg_active`, `trickmsg_slot`, `trickmsg_fill` | read | *The trick messages (the HUD's queue)*. |
| `0x1179E0`, `0x116FB8`, `0x117008`, `0x117048`, `0x117AE8` | `trickmsg_clear`, `trickmsg_tick`, `trickmsg_set_text`, `trickmsg_fill_text`, `trick_message_text` | read | The same. |
| `0x394108`–`0x396C68` (110) | — | skim | Not UI: the graphics manager's methods (27 of its vtable's entries are here) and light instances; [render.md](render.md). |
| `0x3985B0`–`0x3994C0` (7) | — | skim | The icon's draw. |
| `0x3992B8`, `0x399370`, `0x399470`, `0x3994C0`, `0x399978`, `0x399A50` | `ui_listbox_new`, `ui_listbox_load`, `ui_listbox_font`, `ui_listbox_input`, `ui_listbox_refresh`, `ui_listbox_draw` | read, ported | *Pairs, list boxes and progress bars*. |
| `0x399F48`, `0x39A0B8`, `0x39A1C0`, `0x39A288`, `0x39A2B8`, `0x39A2F8` | `ui_listbox_add_ascii`, `ui_listbox_add_key`, `ui_listbox_clear`, —, `ui_listbox_find`, `ui_listbox_select` | read, ported | The list box's choices (`0x39A288` the selected one's value). |
| `0x3998D0`, `0x39A000`, `0x39A258` | — | skim | List box strings (`UILISTBOXSTR`, `UILBAscii`, `UILBStrID`): a choice's string set, and two accessors. |
| `0x39B2B0`, `0x39A6A0`, `0x39A798`, `0x39B300` | `ui_menu_set_count`, `ui_menu_next`, `ui_menu_prev`, `ui_menu_first` | read, ported | A menu over a list its state keeps; the items it may stop on. |
| `0x39B600`, `0x39B620`, `0x39B6A0`, `0x39B728`, `0x39B960`, `0x39BA28`, `0x39BC80` | —, —, `ui_pair_set_drawn`, `ui_pair_activate`, `ui_pair_refresh`, `ui_pair_input`, `ui_pair_draw` | read, ported | The pair (load, flag bit 1, drawn, activation, refresh, input, draw). |
| `0x39BE18`, `0x39BE50`, `0x39BEE8`, `0x39BF78` | `ui_progress_load`, `ui_progress_draw`, `ui_progress_tick`, `ui_progress_set` | read, ported | The progress bar. |
| `0x3A47E0`, `0x3A4800`, `0x3A38C0`, `0x3A3988`, `0x3A5228`, `0x3A5258`, `0x3A59F8` | — | read, ported | An element's box got and set (`+0x60`–`+0x68`, vtable `+0xA4`, `+0xAC`), a vector's; the list box's `+0x74` bits 2 and 5; the text's `+0x74` bit 4. |
| `0x39A340`–`0x39A478` | — | skim | List box entries (`UIListBoxEntry`). |
| `0x39A478`, `0x39A610`, `0x39A650`, `0x39A6A0`, `0x39A798`, `0x39A888`, `0x39A9E8`, `0x39AB50`, `0x39B1F0`, `0x39B300`, `0x39B4B0` | `ui_menu_activate`, —, —, —, —, `ui_menu_focus`, `ui_menu_moved`, `ui_menu_input`, —, —, `ui_menu_select` | read | The menu: activation, load, directions, next and previous items, focus, move, input, draw, first item, select. |
| `0x39B2B0`–`0x39C068` (21) | — | skim | Element methods (`0x39B4B0`, 44 callers), slider and progress. |
| `0x39D410`–`0x39DDD8` (10) | — | skim | Screen methods and its destroy (`0x39C0A8`). |
| `0x3A0A00`–`0x3A2718` (27) | — | skim | Text templates and scrolling text (`UITEXTTEMP`, `UITextUStr`, `UITextLine`, `UITEXTSCBUF`, `UITXTSCRSTR`). |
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
| `0x3A2DD0`, `0x3A3010`, `0x3A3220`, `0x3A3358`, `0x3A3548` | —, `ui_vector_load`, —, —, `ui_vector_draw` | read | The vector element: made, loaded, its channels, its commands, its draw. |
| `0x3A2E40`–`0x3A3A98` (the rest) | — | skim | The vector's other methods, the scroll. |
| `0x39FA08`, `0x39FAC8`, `0x39FB50`, `0x39FCA8`, `0x39F818`, `0x39F888`, `0x396FB8` | — | read | An element's alignment, its event's thread frame, its tick (its anim), its command's values, an anim put on and stopped, an anim's start. |
| `0x379710`, `0x381610`, `0x384B20` | — | read | The graphics manager's indexed Gouraud triangles (`+0x244`) and clipped strip (`+0x24C`), a strip vertex. |
| `0x17FE60`–`0x17FF50` | — | read | The UI input's queries: directions 0x72–0x79, `UIStart`, `UISelect`, `UINext`. |
| `0x228AC0`, `0x195C18`, `0x195BA8`, `0x1959E0` | — | read | The front end's locale and its tables; the common table; a locale file by index (`0x440D38`). |
| `0x376F98`, `0x3765B0`, `0x376478`, `0x377490`, `0x377520` | — | read | The orthographic view onto the viewport (`+0xD4`); the viewport held to the screen window (`+0xBC`); the scissor; the screen mode (`+0x144`); the window's five values (`+0x14C`) (*Widescreen*). |
| `0x228C50`, `0x14F4F8` | — | read | The screen mode from the options; the options' first values from the console's settings (screen, language) and `0x12080000` (km/h, …). |
| `0x1E0008`–`0x1E1318` (144) | — | skim | The front end's tail (`86multiplayermode`) and small state methods; for the front end's round. |
| `0x1E1338`–`0x1E3AC0` (47) | — | skim | The message center's data: messages, characters' names (`kT_CHAR…`). |
| `0x1E3C48`–`0x1E5AE8` (32) | — | skim | The message center overlay (34) and the message view (`cOVState_ViewPopup`, `113ViewMessage`). |
| `0x1E5BC8`–`0x1E6688` (6) | — | skim | Freestyle standings (10): riders, runs, `@TextPulseWhiteOrange`. |
| `0x1E66B0`–`0x1E7BD0` (9) | — | read | Final standings (11): rows above. |
| `0x1E8968`–`0x1E8F18` (6), `0x1E8F48`–`0x1E9010` (3), `0x1E9038`, `0x1E9178` | — | skim | Peak challenge results (22), multiplayer standings (35), a high score list. |
| `0x1F3108`–`0x1F3748` (8) | — | skim | The loading text (`kT_ovrcmnloading`), `ov_pulse_tick`, `0x1F3228`. |
| `0x1F37D8`–`0x1F4770` (13) | — | skim | The lodge (`28lodge`), quit and save prompts, profile load, rider details, cheat characters: front-end states. |
| `0x1F4878`–`0x1F54F8` (15), `0x1F5550`–`0x1F6F78` (14) | — | skim | Buying attributes (`33buyattribs`, `UITRICKBUY`); career stats and highlights (`35car_stat`). |
| `0x1F71E0`–`0x1F7848` (16) | — | skim | Enter the lodge (31), a big challenge's start (29) and failure (30). |
| `0x1F79A0`, `0x1F7EB0`, `0x1F7F50`, `0x1F8110`, `0x1F8120`, `0x1F8160` | `ov_toptimes_setup`, `ov_toptimes_object`, `ov_toptimes_start`, —, —, `ov_toptimes_chosen` | read, ported | The top times (15): its setup, its items as they're made, its start, its answers (not a Ghidra function), its element events (not one either) and its chosen item (*The race's screens in detail*). `ssx3_hud::overlay`. |
| `0x1F91D0`–`0x1FAB50` (7) | — | skim | The options overlay (7). |
| `0x1FAB60`–`0x1FB5D0` (11) | — | skim | Online errors (39): cancel, continue. |
| `0x1FB700`–`0x1FDBD0` (16) | — | skim | The pre-race screens (8, 9, 20, 21); 8's read (rows above). |
| `0x1FDC38`–`0x1FF3F8` (19) | — | skim | Saving the replay (18, 19): the memory card. |
| `0x1FF5D8`–`0x1FFFC0` (7) | — | skim | The rewards (16): cash, boards. |
| `0x200260`–`0x2086C0` (42) | — | skim | The peaks and the map: the transport overlay (33), peak goals and locks. The map object's functions (`0x200700`–`0x2084E0`) are read in [frontend.md](frontend.md), *The map object*. |
| `0x2086F0`–`0x20A0D0` (19) | — | skim | Session points (32): the map's icons. |
| `0x20A1F0`–`0x20A940` (9) | — | skim | Time formatting (`%02.0f:%02.0f`), help text, the PDA template, `0x20A8F8` (the next screen by event type); `0x20A1F0`, `0x20A738`, `0x20A8F8` read (rows above). |
| `0x20A940` | `ov_open_event_screen` | read | The event's screen for state 2 (*What moves them*, [gameflow.md](gameflow.md)) and state 7: in free ride none (gp−0x9F4 = 2 for state 2, 4 for state 7); with a new record the top times (15; online `ov_results_screen`'s), else with rewards the list (16), else `ov_results_screen`'s; outside the challenges `0x2703E0` on the replay; online the session's timer 36,000. Nothing while a replay plays back; none chosen: gp−0x9F4 = 2. Ported (state 7, offline, without the replay's call and with no rewards): `ssx3_hud::flow`. |
| `0x20CBA0`–`0x20E860` (25) | — | skim | The pause checks, the yes/no dialog, the replay menu (17: `0x20DCB0`, `0x20DF80`, `0x20E578`). |
| `0x20E980`–`0x210940` (15) | — | skim | Trophy (`34trophy`), percent complete. |
| `0x210988`–`0x212180` (22) | — | skim | Private messages (40), the keyboard, the profile save (36). |
| `0x2121E0`–`0x2127D0` (9) | — | skim | The autosave (37); `0x212550` (leaves to the front end's states). |
| `0x212830`–`0x21C7E0` (8) | — | skim | The module's static constructor (40 KB: message tables, the HUD's texture hashes and glyph table). |
| `0x21C808`–`0x21D1A8` (39) | — | skim | The overlays' destructors. |
