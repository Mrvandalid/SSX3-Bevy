# Front-end screens, first quarter: `0x180578`–`0x1A7880`

The functions in the first quarter of the `ui-screens` area that [frontend.md](frontend.md) listed as skimmed (293 of them, and one unread), read in full on 2026-10-12. Many belong to screens whose prose in [frontend.md](frontend.md) was already written from a full reading but whose table rows still said *skim*; for those this doc confirms the reading, adds what was missing and gives each function its own row. The rest are new: the unused name keyboard, the start-up memory card check's callbacks, the locale object, the outfit file cache and its index, the rider views' constructor and reset, EA Messenger and its buddy list.

Conventions as in [ui.md](ui.md) (*States and the stack*): a state's vtable slots are `+0x0C` destroy, `+0x24` setup, `+0x2C` exit, `+0x34` start, `+0x3C` transition in, `+0x44` input, `+0x54` transition out, `+0x5C` end, `+0x64` update, `+0x74` before drawing, `+0x7C` draw, `+0x84` event by name, `+0x8C` a child's news, `+0x94` an object made, `+0x9C` an element event, `+0xA4` the menu's question ("answers"), `+0xAC` a pair's question, `+0xC4` a message. **The answers**' question codes come from `ui_menu_input`: 6 is asked on `UINext` (chosen), 7 on `UIPrevious` (back), 8 on `UIOption` (Square), 9 on `UIMisc` (Circle), and the menu's own 1–5 (may it stop on an item, scrolled up, down, the first shown, after a focus); an answer's bit 0x100 plays the item's thread, bit 1 its accepted sound, bit 0x10 its refused one. A dash in the name column of the table means Ghidra has no function there (a method reached only through a vtable that Ghidra never made); the address is right, the name is ours.

## The name keyboard screen (never built)

A screen subclass (`UIScreen` with vtable `0x46CDE0`; constructor `fe_kbdscreen_new` `0x180578(screen, owner)`), the forerunner of the keyboard popup ([frontend-online.md](frontend-online.md), *The on-screen keyboard*). Nothing calls its constructor or its setup (`code-refs` finds no reference to either), so it is dead code; its vtable's `+0x24` is its input.

**Fields**: `+0xD0` the owning state, `+0xD4` the text's capacity (45), `+0xD8` the digit row on (0 at first), `+0xDC`, `+0xE0` the space key on (0), `+0xE4` capitals (1), `+0xE8` 1, `+0xEC` the text (64 bytes), `+0x12C` the same masked with `*` (`fe_kbdscreen_mask` `0x180848`), `+0x16C` the cursor in the text, `+0x170` the key under the cursor (10, `A`).

**The keys**: 40 in a grid of four rows of ten: 0–9 the digits, 10–35 the letters, 36 `arrLeft`, 37 `arrRight`, 38 `spc`, 39 `end`. Each has a label object `keyboard_<name>` and a highlight `cursor_<name>` (`fe_kbdscreen_key_name` `0x180A20`, `fe_kbdscreen_cursor_name` `0x180B00`: the digit or capital letter itself for 0–35).

**The setup** (`fe_kbdscreen_setup` `0x180BD0(screen, ui screen)`): the arrows' and End's labels shown as `<-`, `->`, `END`, their highlights hidden; the letters labelled `A`–`Z` and the digits `0`–`9`, their highlights hidden; `cursor_A` shown; the text set to `mypro1` (`fe_kbdscreen_set_text` `0x180648`: copied, the cursor at its end) and shown in `profilename`.

**The input** (`fe_kbdscreen_input` `0x180F60`): the highlight under the cursor hidden, then the first of the input's left, right, up, down, `UINext` and R2 (`+0x9C`, `+0xA4`, `+0x8C`, `+0x94`, `+0x2C`, `+0xD4`) that is pressed: **left** (`0x180688`) one key back, wrapping 0, 10, 20, 30 to the row's end (+9), and from End (39) to the right arrow (37) when the space key is off; **right** (`0x1806E8`) one forward, wrapping 9, 19, 29, 39 to the row's start (−9), and from the right arrow to End when the space key is off; **up** (`0x180748`) a row up: from the digits (0–9) to the last row (+30; key 8 to End when the space key is off), from the letters' first row (10–19) to the third (+20) when the digit row is off (key 18 to End when the space key is off), else −10; **down** (`0x1807D8`) a row down: from the last row to the first (−30) or, with the digit row off, to the letters (−20); else +10 (key 28 to End when the space key is off); **`UINext`** (`fe_kbdscreen_press` `0x1808B0`): a digit is written at the cursor and the cursor moves on (below the capacity; no terminator written), a letter in capitals or small letters (`+0xE4`) and the cursor moves on, then the terminator; `arrLeft` moves the cursor back (not below 0) and ends the text there, `arrRight` moves it on and ends the text there, `spc` writes a space and moves on; then the owner's element handler (`+0x9C`) hears 0x0D for End and 0x0C for any other key; **R2** (`0x180838`) toggles capitals. The highlight at the new key is shown; the input always says taken.

## The character screens' leftovers

- `fe_charselect_draw` (`0x181470`): the base draw (`uistate_draw`).
- `fe_charsetup_exit` (`0x182C78`): `fe_charsetup_view_on(…, 0)` (the rider view hidden, `+0x4C` off, `+0x48` on), then the base exit.
- **The rider details** (`cFEStateRiderDetail`): before each draw (`fe_riderdetail_predraw` `0x1835C0`) **`Option_2` (the cheat character, value 6) is greyed out** (`fe_item_grey_out`) while `+0x50` is 0: `fe_riderdetail_setup` (`0x183318`) sets `+0x50` to 1 and clears it when the slot's character owns no extra character (`reward_extra_chars_owned`, the Reward interface 13). Its draw (`0x183618`) is the base's; its update (`0x183638`) is the base input, then `fe_charsetup_view_update`.

## The cheat character select

Read in full and as [frontend.md](frontend.md) says (*The rider details*, "Read again 2026-10-11 and ported"): `fe_cheatchar_setup` (`0x182490`), `fe_cheatchar_object` (`0x1824F8`), `fe_cheatchar_ask` (`0x182878`: 1 an index within the entries; 5 the pictures from the first shown, then thread and sound; 6 thread and sound; 7–9 the thread alone; else both), `fe_cheatchar_show_pics` (`0x1828E0`: the six pictures `pic1`–`pic6` given the faces of the entries from the menu's first shown).

## The uber tricks

Read in full; [frontend.md](frontend.md) (*The uber tricks*, and *The 3D rider view* for the pose) has it right. Additions:
- `fe_ubertrick_side_grabs` / `_side_tricks` (`0x183B78`, `0x183C78`): `hilite right` hidden and `hilite left` shown, `helptext_choose` shown and `helptext_custom` hidden; the other the reverse.
- `fe_icon_fit_texture` (`0x183D78(scale, icon, texture)`): no texture hides the icon; else its box becomes the texture's u and v extents × scale × 256 and it is shown. The three scales are gp−0x5A00, −0x59FC, −0x59F8, all **0.8**.
- `fe_ubertrick_setup` (`0x184A20`): the camera's `+0x10` (its fov) is set to gp−0x59F4 = **0.43633235** (25°) after `cam_object_look_at` from (0, 660, 80) at (0, 0, 80).
- `fe_ubertrick_exit` (`0x184BE0`): the player's rider view hidden (`rider_views_show(…, 0)`) while the FEModule exists, then the base exit. `fe_ubertrick_transition_in` (`0x184C28`): entering again, `fe_ubertrick_fill`; never says done.
- `fe_ubertrick_update` (`0x184CD0`): once the view is ready (`+0x48` still 0; the view's character below 10, its model and anims loaded, `+0xCB8`, `+0xCB4`): `+0xCCC` = 1, the controller reset and anim 0x1B4 played at blend −1, `+0x48` = 1, the place (−228, −205, 63) with the quaternion composed of turns of 0 and 0 about the first two axes and a sine/cosine of **0.5410521** (gp−0x59F0, the half angle of 62°) about the third (the axes are bss words at `0x4FEB40`, `0x4FEB50`, `0x4FEB60`), `rider_view_set_place`, the view shown; then the base input.
- `fe_ubertrick_object` (`0x1850F0`): the grab names and values as [frontend.md](frontend.md) lists; `done` −1; `MenuMain` (`+0x4C`), `MenuTrick` (`+0x50`) kept. The name tests are written as a loop that repeats the same six tests six times before the last three; the result is the same as one pass.
- **The answers** (`0x185A48`, no Ghidra function): on `MenuTrick`, 9 the thread alone, else both; on `MenuMain`, 8 and 9 the thread alone, else both.

## The credits

Read in full; [frontend.md](frontend.md) (*The credits*) has it right but for the answers. Additions: the destroy (`fe_credits_destroy` `0x185AE0`) puts the intermediate vtable `0x46CD10` back before the base destroy (`0x39DEE0`; the outfit shop's destroy does the same, so `0x46CD10` is the lighter states' common parent). The draw also sets the graphics manager's render state (gp−0x854's `+0xE84`, word `+8`, bits 5–9 = 0x2A0 >> 5 = 21, the layer); a line beginning `~` draws no text; the line height divides with `div` (a zero height would trap). The event (`fe_credits_event` `0x186520`) answers only back (6) on an element. **The answers** (`0x1864E8`, no Ghidra function): 6 (chosen), 8 (Square) and 9 (Circle) the thread alone; anything else, back included, thread and sound.

## The memory card check at start-up (`cFEStateMemCard`)

Read in full; [frontend.md](frontend.md) (*Profiles and the memory card*, "At start-up") has the flow. Its vtable `0x46B1B0`: `+0x0C` destroy `fe_startcard_destroy` (`0x186B88`: gp−0x1C38 cleared, the base's destroy `0x1D5470`), `+0x24` setup `fe_startcard_setup` (`0x186BC0`), **`+0x44` input `0x187C80`, which takes nothing (returns 0): the start-up check overrides the base's input, so left and right never move the port scan here**, `+0x64` update `fe_startcard_update` (`0x186C60`), `+0x8C` child news `fe_startcard_answer` (`0x1875F0`), `+0xA4` answers `0x186BB8` (always 0x100, the thread alone), `+0xD4` the rows `fe_startcard_rows` (`0x187718`: `mc messages` shown with the manager's status text, `mc_status_text`, wrapped, while the manager's state (`+0x130`) is 2, 3, 6, 0x1F–0x22 or 0x31–0x36, else hidden), `+0x10C` finish `fe_startcard_finish` (`0x187558`).

The constructor (`fe_startcard_new` `0x186A78`) also sets the id `+0x0C` to 1, `+0x23C` to 1, `+0x230`, `+0x234`, `+0x240`, `+0x244` to 0, and the manager's `+0x11C` and `+0x128` to 0. **The manager's error flags**: `0x23C7A8` is true when the manager's `+0x43C` has any bit but 2 and 5–8; `0x23C770` is the manager idle (`+0x130` = 1); `0x23F9F0` sets the port (`+0x428`), `0x23F9B8` takes it (a new port clears the error words `+0x43C`, `+0x440`); `0x23FA30` resets the manager (its file slot −1, state 0, `0x23D448(1)`).

Details beyond [frontend.md](frontend.md):
- **The phases** (`fe_startcard_step` `0x187AA8`): an error on the card skips straight to phase 3; phase 2's end runs phase 3's work in the same call; the newest profile file is taken only in the first port (`+0x428` = 0).
- **After the scans** (`fe_startcard_scanned` `0x187000`, the manager's `+0xA4`): only while `+0x234` is 0. With no error: `+0x230` is the room a profile needs (the device's `+0xB4` of `0x152C18`'s size) when no profile file was found (`+0x22C` bit 0), else 0; short when the free blocks (`0x2418B0` on the port) are fewer, or when the device's free directory entries (`+0xCC`) aren't −1 and are fewer than 1 with no profile file; then `+0x234` = 1 and the manager's state 0x17 (the no-space question); else `fe_startcard_load_next` (`0x1872E0`). With `+0x234` set and the phase at 4 or more, the slot's text (the device's `+0x74` of the manager's `+0xF8`) is written into the state's `+0x9C`.
- `fe_startcard_load_next` (`0x1872E0`): `+0x234` = 1; with the settings on the card (`+0x238` bit 1 clear) the first port and `fe_startcard_load_settings` (`0x187990`); else with no profile (bit 0 set) `fe_startcard_done` (`0x187388`: result 6, and the first time, `+0x1AC` 0, `game_new_femodule`; `+0x1AC` = 1); else the first port and `fe_startcard_load_profile` (`0x187820`).
- The loads: settings (phase 4, result 5, `+0x1BC` = 2, slot 0, the manager's buffer for `0x1529B8`'s size, `mc_begin(…, 2)`, state 0x35, `@loadanim` (anim id 9) on `exclam`, `0x1D9350(…, 1)`, busy `+0x1A8`); profile (phase 5, result 5, `+0x1BC` = 0, `0x152C18`'s size, `mc_begin(…, 1)`, the slot gp−0x1C3C into the manager's `+0xF8` and `+0x1C4`, state 0x35, the pattern `%s-%s*` of the product code and the type's name into `+0x11C`, then as the settings).
- The callbacks: `+0x38` (`fe_startcard_cancelled` `0x1871B8`: the base's `+0x14C`, result 6), `+0x94` (`fe_startcard_msg_cleared` `0x1871F0`: `0x1D83F0`, then the step), `+0xAC` (`fe_startcard_begin` `0x1872A0`: phase 0, the mask −1, `+0x234` 0, `mc_begin(…, 2)`), `+0x90` (`fe_startcard_rescan` `0x187218`: the first port taken, state 0x36, then as `+0xAC` with `+0x1BC` = 2), `+0x48` (`fe_startcard_unformatted` `0x186D08`: step 4, `kT_MEMOVNotFormattedPS2` with the port's name, the dialog with `(1, 1, 0, 0, 0)`), `+0x3C` (`fe_startcard_no_card` `0x186DD0`: step 9, `kT_MEMFENotDetectedStartUpPS2` with the port and the profile's blocks, two buttons `kT_CMNYes` and `kT_MEMOVRetry`, the second highlighted), `+0xB0` (`fe_startcard_busy` `0x186FB0`: phase ≥ 4 and no error), `+0x5C` (`fe_startcard_no_space` `0x1873D0`: step 0x14, `kT_MEMNoSpaceStartPS2` with the port and the blocks, the second button `kT_MEMOVRetry`, highlighted).
- **The answers' news** (`fe_startcard_answer`): after `fe_memcard_answer`, step 0x15: the first port, then the settings' load, or the profile's, or (neither on the card) `fe_startcard_done`; step 10 with 0x0F, or step 4: done; step 0x14 with 0x0F: the base's `+0x14C`, `mcman_tick`, `fe_startcard_load_next`; with 0x10 `+0x1EC` = 1.
- **The finish** (`fe_startcard_finish`): not once done (`+0x1AC`); with the manager's error words not (`+0x440` 0 and `+0x43C` set): after the settings (phase 4) with a profile on the card, the manager reset and the profile's load; else done.

## The autosave state (never built)

`122bAutosave`: constructor `fe_autosave_new` (`0x187C88`, vtable `0x46B0E0`, no caller), setup `fe_autosave_setup` (`0x187CC0`: the screen with its thread 0, `+0x48` 0), update `fe_autosave_update` (`0x187D28`: the base input; at the 240th tick (4 s) its `TransitionOut` thread alongside and `uistack_close_top(…, 1)`).

## The options menu and the options' screens

Read in full; [frontend.md](frontend.md) (*The options*, *The options' screens*) has them. Additions and one correction:
- **`0x188CC8` is the options menu's input (`+0x44`, vtable `0x46C400` + 0x44), not its transition in**: it stores the input object's byte `+4` (the pad it polls) into gp+0x3AC and takes nothing. `gamemodule_load` (`0x22EBB8`) hands gp+0x3AC to `0x26F5C0` (an object's `+0x28`) on its replay path: the pad last used in the options menu.
- `fe_options_setup` (`0x188870`), `fe_options_object` (`0x1888E0`), `fe_options_answer` (`0x188CD8`: 8 and 9 the thread alone; chosen on `8`, and back anywhere, thread and sound when `+0x4C` (may leave) is set, else the sound alone; else both) as [frontend.md](frontend.md).
- **Game**: start `fe_optgame_start` (`0x189628`, `uistate_start`). **Its child news** (`fe_optgame_child_news` `0x189648`), when a child closes: the reset question (`111resetopts`) answered yes (its `+0xBC(2)`): `options_defaults_game`, gp−0x1C20, `fe_optgame_refill`, `speech_set_language(…, 1)`; **the screen position** (`24screen_position`): answered no, the graphics manager's position (`+0x10D8`'s `+0x64`) put back from the options word's bytes 6 and 5; answered yes, the popup's x (`+0xBC(0)`) and y (`+0xBC(1)`) stored in bytes 6 and 5, gp−0x1C20; **the video calibration** (id 27) answered yes: `options_defaults_game` and the refill (no speech call); in every case the Option interface committed. `fe_optgame_refill` (`0x189D98`): the language box by bits 22–24 (the strings reloaded with its selected value, the root refreshed), speed by bit 19, widescreen by bits 20–21; the screen position applied from bytes 6 and 5; the screen mode (`0x228C50`). The answers `0x189990` (9 the thread, else both), pairs `0x1899A8` (next nothing, else the thread).
- **Sound**: setup `fe_optsound_setup` (`0x18A2D0`: `141advsettings`, its thread 0, the fill; `ongroup` drawn online (gp−0x1680 = 1), `fegroup` offline, `7` drawn online and passed over offline), start `0x18A8A8`, child news `fe_optsound_child_news` (`0x18A410`: the reset answered yes: `options_defaults_audio`, the speakers, the five values given the sound object, the fill; gp−0x1C1C set even on no; nothing committed), fill `fe_optsound_fill` (`0x18B3B8`; the sliders' maximum `+0x78` is 12), speakers `fe_optsound_set_speakers` (`0x18BF30`: the box's 0 stereo → system 1, 1 surround → 2, 2 mono → 0, 3 → 3, else 1; when the sound system's mode query (`+0x118`'s `+0x1D8` object, `+0x14`) answers 1, the sound object is rebuilt in that mode with its music, effects and speech volumes, DJ and arcade switches and its `+0x534` kept (`audio_fe_leave`, `sound_object_destroy`, `audio_system_create`, `audio_fe_enter`, the music's `+0x24` with `+0x534`)). Answers `0x18A8C8`: 6 (chosen) nothing, 9 the thread, else both; pairs `0x18A8F8` as the game's.
- **HUD**: setup `fe_opthud_setup` (`0x18C160`), start `0x18C1D0`, child news `fe_opthud_child_news` (`0x18C1F0`: the reset answered yes: `options_defaults_hud`, the fill, gp−0x1C18), fill `fe_opthud_fill` (`0x18C4B0`: `Menu`'s items `1`–`3` valued 0–2, the one matching bits 30–31 drawn and selected, the others hidden; the menu runs across), answers `0x18C2A8` as the sound's.
- **Controller**: setup `fe_optcontrol_setup` (`0x18C6D8`: `22control`, `1lb`/`2lb` Off/On, `3lb`/`4lb` `kT_20PresetDefault`/`kT_OVRCMNPro`, both rumbles stopped, the fill), exit `fe_optcontrol_exit` (`0x18C8F0`: both rumbles stopped, the base exit), child news `fe_optcontrol_child_news` (`0x18C948`: a child opening stops both rumbles; the reset answered yes: `newplayer_init`, the fill, gp−0x1C14), answers `0x18CD18` (6 nothing; 5 on the menu's third or fourth row shows that player's layout, `0x147618`; 9 the thread; else both), pairs `0x18CDE8` (next nothing, else the thread), fill `fe_optcontrol_fill` (`0x18CDF8`), layout `fe_optcontrol_show_layout` (`0x18CF88`: `CtrlPS2_default` (gp−0x1B34) and `default text` drawn for the default, `CtrlPS2_pro` (gp−0x1B30) and `pro text` for the pro).
- **Save and load**: setup `0x18D2B8` (`25saveload`, thread 0), answers `0x18D470` (8 and 9 the thread, else both), child news `fe_saveload_child_news` (`0x18D498`) as [frontend.md](frontend.md) says; the slot is `+0x44` held at 0 or more; the views reset are view 0 loaded as `rider_view_load(…, 0, 4, 0)` and view 1 as `(…, 1, 0, 0)`; the new state is pushed in place and `TransitionOut` played alongside.

## The device select and the profile screen

Read in full; [frontend.md](frontend.md) (*The save screens*) has them. Additions and corrections:
- The device select's vtable `0x46BE68`: `+0x12C` `fe_devselect_help_ok` (`0x18E1B0(state, hidden)`: when it changes, `ps2x` and in a load `btext3a`, in a save `btext3`, `btext5`, `ps2sq` shown or hidden together; kept at `+0x234`), `+0x134` `fe_devselect_help_delete` (`0x18E2F8`), `+0x13C` `fe_devselect_help_select` (`0x18E3A0`). Its chosen event with no file in a replay or settings load runs the base's `+0x17C` (the busy message) instead of the question.
- **The device select's answers** (`fe_devselect_answer` `0x18DE08`): 6 (chosen) and 8 (Square): thread and sound with a card in the port (the device's `+0x1B4`), else the thread; 9 the thread; else (back included) both. [frontend.md](frontend.md) calls the second one misc; it is Square.
- **The profile screen's answers** (`fe_profileload_answer` `0x18EEF0`, checked in the disassembly): 6 (chosen) thread and sound with a card in the port, else the thread alone; 8 (Square) the thread in a load, else thread and sound when `+0x220` (delete allowed) is set, else the thread; 9 the thread; else (back included) both. [frontend.md](frontend.md)'s "chosen the sound alone with a card, else nothing" is wrong, and so is "misc and back the thread".
- The profile screen's vtable `0x46BC10`: `+0x7C` draw `0x18EED0` (the base's), `+0x12C` `fe_profileload_help_ok` (`0x18EFA8`), `+0x134` `_help_delete` (`0x18F0F0`), `+0x13C` `_help_select` (`0x18F1A0`), `+0xD4` the rows `fe_profileload_rows` (`0x18F2B0`: with the list on (`+0x214` = 3) `fe_profileload_rows_card` (`0x18F2F0`), else `fe_profileload_rows_none` (`0x18FA10`: with the card checked and the device ready, the list on and the rows; else every row greyed off and passed over)).
- `fe_profileload_titles` (`0x1902F8`) also sets `onmenu` inactive and `offmenu` active (the elements' `+0x3C`).

## The profile select and the multiplayer select (never built)

- **The profile select** (`05sel_prof`, id 8): `fe_profsel_new` (`0x18EAD0`, vtable `0x46BD98`, no caller), setup `0x18EB10` (thread 0), event `fe_profsel_event` (`0x18EB78`, on an element): focus colours it green (A 1, R 0, G 1, B 0), focus lost white, chosen red (A 1, R 1, G 0, B 0) and the flow's next with its value, back the flow's back; each pushed in place.
- **The multiplayer select** (`86sel_multi`, id 22): `fe_mpselect_new` (`0x1A3088`, vtable `0x468E88`, no caller), setup `0x1A30C8`, objects `0x1A3130` (`1` value 0, `2` value 1), event `0x1A3198` (chosen: the flow's next with the value; back: the flow's back).

## The multiplayer circuit

`fe_mpcircuit_setup` (`0x1A3290`: `108cct_select` with its thread 0; `ListBox` made to run across and wrap round (flag bit 0 cleared, bit 7 set), then filled by `0x1A34D8`, **which is empty**: the list box gets no choices), the object hook `0x1A3338` (empty), start `fe_mpcircuit_start` (`0x1A3340`: the thread named after the list's selected choice (`0x39A258`) played alongside, `0x1A34E0` (empty), `uistate_start`). So the circuit's list is empty in the retail game; `fe_mpcircuit_event` (read) moves it. `0x1A34E8` (inside `0x1A34E0`'s 16 bytes) returns −1 and has no caller. `fe_peaks_locked_max` (`0x1A34F0`, no caller): over the two used slots (`newplayer_nth_used_slot`), the larger count of peaks 1 and 2 still locked (`player_peak_locked`).

## The main menu, the bragging rights, the title and Bonus Material

- `fe_mainmenu_child_news` (`0x195360`): a child closing (0x16) that answers yes (`+0xBC(0)`): the pad polled `+0x14` = `+0x50`, `+0x48` = 1, the element `+0x4C` given its event-2 thread (`0x39FAF0`) and the state's own chosen event on it (so the choice is made again, now with `+0x48` set); then `hl`, `3 help multi`, `btext5`, `ps2sq` shown. This is the news of the multiplayer mode popup (`cFEPopupSelectMultiplayerMode`), which never shows ([frontend.md](frontend.md), *The main menu*), so it is dead in practice.
- `fe_brag_online_answer` (`0x194478`, from `0x1941A0` online when the child's `+0x18` is 0x838): yes (0x0F) sends the setup manager (gp+0x2F4) message 0xF9 (`0x265490`: a 0x10C message queued and the manager's state 0xB) and calls the empty `0x1A9510`; else the online base's child news.
- The title's `+0x8C` (`0x1949B8`) is empty. Bonus Material's start `fe_bonus_start` (`0x195618`, `uistate_start`) and answers `0x1955F0` (8 and 9 the thread, else both).

## The FEModule base and the locale object

- `femodule_base_destroy` (`0x195808`): the vtable `0x46D4B8`; the UI engine destroyed (`0x3976C0(…, 3)`), `0x369AE8` on the graphics manager, the particle textures (`+0xB5AA0`) destroyed, the outfit cache (`+0x1A70`, `boltcache_destroy`) and the rider views (`+0xB0`, `rider_views_destroy`) destroyed, the camera view's vtable set to `0x45B4D0`, the mode base's vtable `0x46D5B0`, freed with bit 0. `femodule_destroy` (`0x1A1D88`): the vtable `0x46D400`, the two online objects destroyed (`0x2636D8` at `+0xB5ABC`, `0x2633A0` at `+0xB5AB0`), then the base's destroy.
- **The locale object** (the strings, the game manager's `+0x8C`; `fe_locale_new` `0x1958B8`, from `0x228AC0`, vtable `0x46BBD8`): byte `+0x00` 0 (a "show keys" switch: when set, every lookup gives the placeholder), `+0x01` the language, `+0x02` 4, `+0x03` bit 0 locks the files (no free), `+0x08` twenty slots of `LocaleFile` (0x14 bytes each; byte 0 its language), `+0x58` the set loaded (1 the front end's, 2 the game's), `+0x5A` a placeholder string. The files by slot (`0x440D38`): 0–3 `cmn`, 4–7 `fe`, 8–11 `cr`, 12–15 `ov`, 16–19 `tos`, each in American, French, German, Spanish; `0x440D88` gives each slot its language (0–3). Its methods: `+0x0C` destroy `fe_locale_destroy` (`0x195928`: all freed), `+0x1C` **set the language** `fe_locale_set_language` (`0x195AD8`: when it changes and the files aren't locked, all freed, the common file of the language loaded (`0x1959E0`), then the front end's set (`0x195C18`) when `+0x58` is 1, else the game's (`fe_locale_load_ov` `0x195E18`: `+0x58` = 2, the `ov` file of the language)), `+0x24` **look up** `fe_locale_lookup` (`0x195EF0`: in the slot order, the first loaded file of the current language that has the key; none, or the show-keys byte set: a single space, written into `+0x5A`), `+0x2C` **has** `fe_locale_find` (`0x195FA8`: the first loaded file of any language with the key, or 0). `fe_locale_free` (`0x195A88`) frees one slot, `fe_locale_free_all` (`0x195980`) all twenty; `fe_locale_leave_fe` (`0x195D88`, from `gamemodule_enter`) frees the `fe` and `tos` files, `fe_locale_free_ov` (`0x195E90`, from `femodule_enter`) the `ov` files, both unless locked.

## The audio options and the radio

Read in full; [frontend.md](frontend.md) (*The audio options and the radio*) has them right: `fe_audioopt_setup` (`0x196180`: in a race the `hud` state's message 3, `142audio_pda`; else `140audio` and the music screen 4), `_exit` (`0x196260`), `_transition_in` (`0x1962E0`), `_start` (`0x1963B0`), answers `0x196B40`; `fe_radio_exit`, `_start` (`0x196F38`: the menu restored, `+0x150` (the first row shown) 0, the rows, the song playing, the buttons and help for song 0), `_transition_in`, `_object`, `_answer` (`0x197808`), `_order`, `_show_rows`, `_show_titles`, `_show_boxes`, `_show_arrows` (`arr_up` `+0x1EC`, `arr_down` `+0x1F0`), `_show_playing` (`kT_16NowPlaying`, `kT_16Artist` formatted with the title and artist, each hidden when empty; both hidden past the songs), `_show_count`, `_show_help` (into `helptext`, `+0x1E8`; nothing without it), `_show_buttons`, `_show_money`, `_show_free`, `_song_title`, `_song_artist`. Two details: the radio's chosen answer refuses (0x10) **an owned song when buying, the money under 5,000 and six or more songs owned**, even though choosing it only toggles it in the playlist (the port's `Radio::answer` does the same); and the help, buttons and answers index the song by the row's song (`+0x4C`), but the start and transition in pass song 0.

## The outfit shop's leftovers

- `fe_charequip_destroy` (`0x199180`, vtable `0x46A188` + 0x0C): the icons archive's request given back (`boltcache_release`, `+0xA64`) and `+0xA64` −1; the icon texture (`+0xA68`) and the preview textures (`+0xA70`, `+0xA74`) given back to the graphics manager (`+0x194`), all −1; the preview's request dropped (`fe_charequip_drop_preview`); the vtable `0x46CD10`, the base destroy.
- `fe_charequip_exit` (`0x199388`): the player's view's layer override (`+0xC2C`) back to −1, the base exit.
- `fe_charequip_drop_preview` (`0x19A4D0`): the preview's cache request (`+0xA6C`) released when held; the file name `+0x960` emptied, the delay `+0x95C` and `+0xA6C` −1.
- Three functions with no reference anywhere (dead code): `fe_charequip_icons_wait` (`0x19A218`: the icons archive's arrival, `+0xA60` set and the focus again: the update does this itself), `fe_charequip_view_drop` (`0x19A790`: `rider_view_drop_models(view, 0)` for the player's view), `fe_charequip_scroll_rows` (`0x19AD50(state, n)`: the six rows shifted by n (−6…6) by copying each row's colour, text and drawn bit from its neighbour, then the rows uncovered filled (`fe_charequip_row` or `_row_buy`); beyond ±6 all rows again).

## The outfit file cache (`BoltFileIndexManager`)

The FEModule's `+0x1A70` (0xB4030 bytes; `boltcache_new` `0x19CE28` keeps it in gp−0x1780 and resets it). It holds the files of the riders' outfits, **ten characters × 256 entries of 0x120 bytes** (`+character × 0x12000 + entry × 0x120`), with **a total of at most 10,000,000 bytes** (`+0xB4000`), the reads pending (`+0xB4004`) and a stamp counter per character (`+0xB4008` + character × 4, starting at 1).

**An entry**: `+0x00` the state (0 idle (its data may still be held), 1 loaded, 2 reading, 3 queued), `+0x04` the file's name (256 bytes), `+0x104` the data, `+0x108` the asynchronous read, `+0x10C` read asynchronously, `+0x110` the kind (8 model files, 0xB textures, 9 the shop's icons and previews), `+0x114` the references, `+0x118` the data's size, `+0x11C` the stamp (0 not yet ordered).

- **A request** (`boltcache_request` `0x19DA48(cache, character, name, kind, async, unordered)`, 11 callers): **found by name** (`boltcache_find` `0x19D460`): the stamp taken (or 0 when unordered); a synchronous request on it clears `+0x10C`, waits out (`0x3DF528`) a read in progress, **without unpacking it or counting it off the reads pending**, loads a queued one at once, and makes it loaded with `+0x108` −1; an asynchronous one on an idle entry makes it loaded (its data still held); one more reference; the entry returned. **Not found**: an entry taken (`boltcache_free_entry` `0x19D3E8`: the first idle one without data, else the idle one with the oldest stamp, else −1) and cleared (`boltcache_clear`), the stamp (or 0), the name, kind and async flag, one reference; with a stamp and either synchronous or nothing reading, its load starts at once, else it is queued (state 3).
- **The load** (`boltcache_start_load` `0x19D8F0`): the file's size (`0x317C88`), room made for it (`boltcache_make_room` `0x19D5B0`: while the total plus the size would pass 9,999,999, idle unreferenced entries with data of the other characters cleared one by one, then of this character the oldest first), the buffer allocated (`Bolt FileData`; when that fails, the allocator's lock `0x538500` waited and released (`0x3E52E8`, `0x3E5348`), `boltcache_evict` (`0x19D770`: as `make_room`, by the size wanted rather than the limit) and tried again), the size counted; synchronous: read at once (`0x3E1708`), loaded (1); asynchronous: the read started (`0x3DF298`), reading (2), one more read pending.
- **Unpacking** (`boltcache_unpack` `0x19D038`): when the data is compressed (`0x3B4368` gives the unpacked size), room made, a buffer `UncompressedData` allocated (with the same retry), unpacked (`0x3B4348`), the packed buffer freed, the total and the entry's size updated.
- **The tick** (`boltcache_tick` `0x19D288`, from `femodule_tick`): each entry reading whose read has ended (`0x3DF4D0` = 1) is closed, unpacked, made loaded when referenced or idle when not, one read fewer; when none is left pending, `boltcache_start_oldest` (`0x19D178`: the queued entry of this character with the oldest stamp, else of another character, starts loading). Every queued entry also starts while nothing is reading.
- **Releasing** (`boltcache_release` `0x19DC58(cache, character, entry)`): one reference fewer; at none: a read in progress that has ended is closed, unpacked and counted off (one still running stays reading, to be made idle by the tick); then an entry without data is cleared, one with data made idle (kept for reuse until room is needed).
- **Ordering the queue** (`boltcache_queue_models` `0x19DF58`, `boltcache_queue_textures` `0x19E0A8`, from `rider_view_ask_models` and `rider_view_ask_worn_textures`): the character's 256 entries sorted (`qsort` with `boltcache_cmp_models` `0x19DD48` or `boltcache_cmp_textures` `0x19DE50`: queued entries of kind 8 (or 0xB) with no stamp first, among them by name, case ignored), then each such entry in that order given the next stamp and, while nothing is reading, started: so a rider's files are read in name order.
- **Read again and ported 2026-10-14** (`ssx3_hud::outfit_cache`, the rider views' asks in `ssx3_hud::rider_view`): `boltcache_find` compares the names case and all; a request found with no stamp asked (unordered) has its stamp set to 0; `boltcache_tick` walks every character's entries, a synchronous queued one loading at once while nothing reads; `boltcache_start_oldest` takes a later queued entry over the best when the best's stamp is 0 or the later one's is older; `boltcache_free_entry` and `make_room`'s second pass keep the first of equal stamps; `boltcache_start_load` holds the data from the read's start (`+0x104`), its size counted then. `rider_view_ask_models` (`0x19FF38`) asks for each record item's part file (the Bolt item's `+0x28`, kind 8, asynchronous, unordered) and clears `+0xCBC` and `+0xCB4`; `rider_view_load_models` (`0x1A0138`) and `rider_view_load_textures` (`0x19FD90`) wait for every entry the view maps, then take each in and give it back; `rider_view_ask_all_textures` (`0x19E828`) asks for the textures of every item of texture kind 6; `rider_view_drop_models` (`0x19FAB0`) gives back the texture entries still mapped but kind 6's. (Ghidra's `boltidx_model` and `boltidx_texture` are the texture and the part file's entries, the other way round from their names.)
- Queries: `boltcache_ready` (`0x19E270`: the entry loaded), `boltcache_data` (`0x19E2E8`: its data when loaded, else 0), `boltcache_take_data` (`0x19E368`, from `0x15AF30`: the data handed over and forgotten, its size uncounted). `boltcache_reset` (`0x19CEA0`: every entry cleared, the totals 0, the stamps 1; the index table made (0x1F44 bytes) or reset), `boltcache_free_all` (`0x19CF78`: every entry cleared, the index table freed), `boltcache_destroy` (`0x19CE58`).

**The index table** (gp−0x1784, `boltidx_new` `0x19CB70`, `boltidx_reset` `0x19CB98`): which cache entries hold each rider view's files. 400 records of 16 bytes (`+0x00` the key, view << 16 | item; `+0x04` and `+0x06` bit masks by view; `+0x08` the model file's entry, `+0x0A` the texture file's; `+0x0C`, `+0x0E` previous and next by index), 400 bucket heads at `+0x1900` (the key mod 400, a `div`), the free list's head at `+0x1F40`. `boltidx_find` (`0x19C970(table, view, item, create)`: the bucket's chain walked; not found and asked to create with a free record, the record taken off the free list (`boltidx_take_free` `0x19C8B8`) and linked at the chain's end or as its head; not found otherwise 0; the key written into what it returns), `boltidx_free` (`0x19CAA8`: unlinked, cleared, onto the free list), `boltidx_prev`, `_next`, `_index` (`0x19C908`, `0x19C930`, `0x19C958`). `boltidx_model` (`0x19CD20`) and `boltidx_texture` (`0x19CC18`) give the entry for (view, item) when the view's bit is set, else −1; `boltidx_set_model` (`0x19CD70`) and `boltidx_set_texture` (`0x19CC68`) set it with the bit (creating the record), or with −1 clear the bit and free the record once both masks are empty.

## The rider views' set-up and reset

- `rider_views_new` (`0x1A03F8`): the two views (`rider_view_new` each); `rider_views_destroy` (`0x1A0458`: both reset, then destroyed from the last); `rider_views_load` (`0x1A04D0`: the views' players `+0x04` = 0 and 1); `rider_views_release` (`0x1A0500`: both reset); `rider_views_nth` (`0x1A0570`: a view's address, from the online `0x1DCBB8`).
- `rider_view_new` (`0x19E408`): character and player −1, the model, controller and fields `+0x08`–`+0x18` 0, **256 texture records** of 12 bytes from `+0x1C` (the texture −1, a name), `+0xC1C`–`+0xC28` cleared, `+0xC2C` −1, the place and board quaternions from the identity at `0x4FEC30`/`0x4FEC40`, the emitters `+0xC70`, `+0xC74` 0, the flags `+0xCB4`–`+0xCC8` 0, `+0xCCC` 0, `+0xCD4` −1. `rider_view_destroy` (`0x19E4D0`): the reset, each held texture given back to the graphics manager, freed with bit 0.
- **The reset** (`rider_view_reset` `0x19EBD8`, also from the save screen's new game): the model (`0x30D268`), the controller, both emitter sets destroyed and cleared; the files given back (`rider_view_release_files` `0x19ECA0`: for each item of the character's record (`charsave_record`, `+0x28C` the count, `+0x290` 4-byte entries), the model and texture entries the index table holds for this view released and their bits cleared); `+0xCC8` 0, `+0xCD4` −1, character and player −1, `+0xC78` 0.
- `rider_view_find_bones` (`0x19E6B8`, from `rider_view_anim_setup`): the model's bones by name into `+0xC7C`–`+0xCB0`: `head`, `hips`, `handleft`, `forearmleft`, `thighleft`, `shinleft`, `footleft`, `handright`, `forearmright`, `thighright`, `shinright`, `footright` (skeleton 0), `board_rootg`, `board_childg` (skeleton 1).
- `rider_view_find_texture` (`0x19F8B0`, from `rider_view_upload_textures`): a texture record (`+0x18` the count) by name, its texture or −1.
- `rider_view_drop_models` (`0x19FAB0(view, record)`, from `rider_view_ask_worn_textures`): for each of the character's Bolt items (`bolt_char_items`, 0x38 bytes), its model file's entry given back and unmapped, **except an item of type 6** (byte `+3`), which is kept and clears `+0xCB8` (the textures to be loaded again); with none such, `+0xCB8` = 1.
- **The speech** (`rider_view_speak` `0x1A0390`, from `fe_charsetup_view_update`): `+0xC1C` set: the rider's front-end line `0x2A14A0(sound, character)`, cleared; else `+0xC20` set: `0x2A13D8(sound, character)`, cleared. `fe_charselect_event` sets `+0xC20` (and clears `+0xC1C`) when a character is chosen; `fe_charequip_event` sets `+0xC1C` (and clears `+0xC20`); so the character setup speaks the rider's line when it next updates the pose.
- No reference reaches these (dead code): `rider_view_move` (`0x19F450`: a vector turned by the view's quaternion and added to its place, then the pose), `rider_view_move_board` (`0x19F5B0`: the same for the board; its 456 bytes also hold five functions Ghidra never made and nothing calls: `0x19F620` a turn by an angle about an axis composed into the quaternion, `0x19F6E0`, `0x19F700`, `0x19F728`, `0x19F750` a bone's pose record by the bone table `+0xC7C` (the model's `+0x2C` + bone × 32, and parts of it)), `rider_view_anim_id` (`0x19F778`, `anim_current_id(controller, 2)`), `rider_view_anim_query` (`0x19F798`, `0x3127D8(controller, 2)`).

## The FEModule's anims and UI sounds

- `fe_anims_load` (`0x1A2B38`, from `femodule_load`): `data/char/anm.big` opened (`0x3DE8A0`, priority 100); one `AdfDataSourceFE` bank (0x18 bytes, `0x310F78`) of `|data/char/fe.afl` (the name at gp−0x1730) kept at gp+0xD20 and registered as bank 0 in the anim index (gp+0xDA4, `0x314C58`), `0x314DD8`; the bigfile closed. `fe_anims_release` (`0x1A2BF8`): the bank unregistered (`0x314D10`), `0x310E38`, destroyed.
- `feuisound_new` (`0x1A2E58`, vtable `0x468F88`) and `ovuisound_new` (`0x1A2F70`, vtable `0x468F58`). **Their plays**: `feuisound_play` (`0x1A2E90`): 1 → `fe_sound` 2, 2 → 3, 3 → 1, 4 → 4, 5 and 6 → 0; `ov_ui_sound_play` (`0x1A2FA8`): 1 → 11, 2 → 12, 3 → 10, 4 → 13, 5 and 6 → 9; any other id plays nothing.

## The async loader's extras

[frontend.md](frontend.md) (*The front end's async loader*) has the slots. `fe_async_init` (`0x1A3680`, from `0x226948`, unread until now): each of the five slots' name emptied, `+0x100` 0, `+0x104` −1, `+0x108` 1, `+0x10C` 0, `+0x110` −1, `+0x114` 0, `+0x118` −1. `fe_async_open_bigfile` (`0x1A35C8`, from `0x226948`): `data/ui/mapgfx.big` opened (priority 100, handle `+0x58C`) when it exists (`0x317C60`); `fe_async_destroy` (`0x1A3620`): closed, freed with bit 0. `fe_async_request_session` (`0x1A3830(loader, session, slot, async)`, from `0x208F58`): with a session (≥ 0), the name `|<picture>.ssh` from the Mission interface's `mission_session_picture`, `+0x108` the async flag, state 1. `fe_async_drop_all` (`0x1A3C88`, from `0x22FA88`): every slot holding a buffer gives its texture back at once, frees the buffer, `+0x118` 0, `+0x110` −1 (no 14-frame wait, unlike `fe_async_release`).

## EA Messenger (`cFEStateNetMessenger`, `279EAMessenger`)

Online only: it needs EA's buddy server (gp+0x250, `BuddyMan`; [network.md](network.md)), so it can't run today. Every buddy call first makes sure of the manager (`buddy_create` if none, `0x2610F0` connect if `0x261188` says it isn't, `lobby_disconnect` if it still doesn't exist); that preamble is left out below. Constructor `fe_messenger_new` (`0x1A3E00`: the online base, vtable `0x467B68`, id 0x46; three empty strings `+0x6D0`, `+0x6D4`, `+0x6E0` (gp+0xDB8), the list (a vector: `+0x6E8` begin, `+0x6EC` end, `+0x6F0` capacity) empty, `+0x6DC` the last refresh, `+0x6F4` the first row shown, `+0x6F8` the pending entry −1).

Its vtable: destroy `fe_messenger_destroy` (`0x1A3ED8`: the parent's `+0x104`, the list cleared and freed, the strings destroyed, the online base's destroy), setup `fe_messenger_setup` (`0x1A3FA0`: the screen, thread 0, the list built and shown), start the online base's (`0x1A8808`), input `fe_messenger_input` (`0x1A41A8`: L1 (`+0xDC`) selects the pending entry `+0x6F8`, `fe_messenger_select`), update `fe_messenger_update` (`0x1A4018`: every 60 ticks of the game manager's counter the rows refreshed; then the base's update `0x1A87A8`), child news `fe_messenger_child_news` (`0x1A4C90`: popup 0x809 → `+0x10C`, 0x80B → `+0x114`, 0x80C → `+0x11C`, else the base's), objects `fe_messenger_object` (`0x1A41F8`: `TextTitle` `kT_BTNEAMessenger`, `TextFindUser` `kT_231FindPlayer`, both shown; `TextBuddyLocation` shown and wrapping; `TextEqGoToNext` hidden with `kT_279GoToNext`; `playerMenu` takes input), event `fe_messenger_event` (`0x1A4368`), answers `fe_messenger_answer` (`0x1A4338`: 4 (scrolled) the first shown and the rows, nothing; else both), `+0xC4` the base's messages, `+0xCC` the help `fe_messenger_help` (`0x1A4078`: five lines, the title `kT_BTNEAMessenger`, the messages `kT_HELP279BuddiesOnline`, `…ReadMessages`, `…StoreBuddies`, the buttons `kT_HELPCmnChangeHighlight` (3), `kT_HELP279SelectBuddy` (0), `kT_HELP279FindUser` (2), `kT_HELPCmnPrevious` (1), `kT_POPUPCMNNextChallenge` (6)), `+0xFC` messages by code `fe_messenger_message` (`0x1A5048`), `+0x104` `fe_messenger_set_presence` (`0x1A3E68`: the manager's presence `0x262490(1, 10)`, 10 being "in Messenger"), `+0x10C` `fe_messenger_found_answer` (`0x1A4960`: yes on "user found" opens that persona's buddy popup (`0x1A98C8`, `0x1AB3A8`) unless it is yourself (`stricmp` with the login's name)), `+0x114` and `+0x11C` (`fe_messenger_popup_answer_b` `0x1A49D8`, `_c` `0x1A4B58`: a buddy popup's buttons 0x0F–0x12 handed to the online base's buddy actions `0x1ABB68`, `0x1ABD08`, `0x1ABE90`, `0x1ABC88`, and the list rebuilt and refreshed).

- **Events**: focus on a row (`persona00`–`persona14`): the buddy shown (`fe_messenger_show_buddy`), the row's `ps2X%02d` shown alone (`fe_messenger_focus_row` `0x1A5FF0`), the scroll bar placed, the row coloured as focused; focus lost: its `ps2X` hidden, the row black, its colour as unfocused; then the help popup (`0x1A8950`) as for any other event; chosen: the buddy at the row's value opens its popup; back: the parent's news `(state, 0x14)`; Circle: the keyboard popup (`0x1A9188`: `kT_231FindPlayer`, empty, 16 characters at most; Space on, key 0x35 off); Enter (0x0D, `fe_messenger_keyboard_done` `0x1A4788`): from the find (`+0x18` 1) `fe_messenger_find`, from a message (2) the text sent to the chosen buddy (`0x2623B8`).
- **Finding a player** (`fe_messenger_find` `0x1A4848`): a name under 3 characters: the popup `kT_POPUP220PersonaNameLength` with OK (0x806); else `kT_POPUP231SubmittingFind` (0x807), the name kept in `+0x6D4`, the lobby asked (`0x25E3F8`). Its replies: found (message 0xE3, `fe_messenger_user_found` `0x1A4D20`: the persona into `+0x6D0`, `+0x6D8`, the popup `kT_POPUP279UserFound` with the name (0x809)); yourself (0x10E, `fe_messenger_self` `0x1A4DC8`: `kT_279LookingForSelf`, OK, 0x808); a network error (0x102, `fe_messenger_net_error` `0x1A4FE8`: while a child is open and the open popup is the search (0x807), `fe_messenger_find_error` `0x1A4E60`: error code `0x696E616D` the name-length popup (0x806), `0x69706572` `kT_POPUP279InvalidName` with the name then `kT_POPUP279UserNotFound` (0x80A); else the base's messages).
- **Messages by code** (`fe_messenger_message`): 0x107 rebuilds the list, then with 0xEA, 0xEC, 0xED, 0xEF, 0xF1, 0x106, 0x109–0x10B, 0x112, 0x113: unless `+0x6AC`, the online names added, the pending entry, the rows, `0x1AB408`; others: `0x1AB408` and the base's messages.

**The list** (`+0x6E8`, strings `cBXString`): `fe_messenger_list_build` (`0x1A58D0`: cleared; first the senders of the pending messages (the manager's `+0xBC` list, `0x263030`, when `0x262190` finds them), then the buddies with `+0xA7` set (online) that aren't blocked (`0x262E50`) and not `0x262128`, then those `0x262128` and not blocked, then those with `+0xA7` clear, not blocked, not `0x262128`; `playerMenu`'s count set), `fe_messenger_list_add_online` (`0x1A5510`: each buddy `0x262160` says to add, not yet listed), `_list_clear` (`0x1A5488`), `_list_has` (`0x1A5708`), `_list_find` (`0x1A57A0`, by a C string; −1), `_list_find_str` (`0x1A5838`, by a string object), `_list_prune` (`0x1A6EA8`: names the manager no longer knows (`0x262220` < 0) removed, from the end), `_list_index` (`0x1A4778`: the first shown + the row), `fe_messenger_buddy_kind` (`0x1A46A8`: 0 when `0x262128` knows the name, else 2 when `0x263060` does, else 1), `fe_messenger_next_pending` (`0x1A52E8`: `+0x6F8` the list index of the first pending message's sender, else of the first challenger (`0x262660` > 0, `0x263358`), else −1), `fe_messenger_query_buddies` (`0x1A6FA8`, no reference: each `0x262128` buddy neither blocked nor `0x262760` asked `0x261C20(…, 2)`).

**The rows** (15, `persona%02d`): `fe_messenger_refresh` (`0x1A69B0`: pruned, the next-pending icons (`fe_messenger_show_next` `0x1A6CD8`: `ps2L1` and `TextEqGoToNext` shown while something is pending, `IconNextMessage` for a message, else `IconNextChallenge`), the window from `+0x6F4` (held so the last 15 fill it), each row (`fe_messenger_row` `0x1A71E8`: an empty row hidden icons, a blank name; a buddy's icon by kind (`fe_messenger_row_icon` `0x1A6400`: 1 `IconMessage%02d`, 0 `IconBlocked%02d`, 2 `IconChallenge%02d`, 3 none): blocked 2, `0x2620D8` 0, `0x262760` 1, else 3; the name and the list index (`fe_messenger_row_text` `0x1A6650`)) and its colour; `playerMenu`'s count (1 when empty), the focused buddy shown; the remaining rows blanked). **Colours** (`fe_messenger_row_colour` `0x1A66E0`, the row's `overlay%02d`): focused (A 1, R 0.60784316, G 0.24313727, B 0: (155, 62, 0)) and the name white; else past the list clear (0, 0, 0, 0); else by the kind: 0 grey 0.5019608; 2 (0.5372549, 0.7411765, 0.8745099); 1 or other (0.30588236, 0.54509807, 0.7019608) (gp−0x596C…−0x594C). `fe_messenger_show_buddy` (`0x1A60A8`): an empty list: `TextBuddyName` a space, `TextBuddyLocation` `kT_279NoBuddies` when the manager is connected (`+0xE8`) else `kT_CMNUpdateEAMsgr`; else the row's buddy: its name into `+0x6E0` and `TextBuddyName`, both texts shown, and its presence (`fe_messenger_show_presence` `0x1A73C8` with `0x263120`) when online (`0x263060`), else `kT_279PresenceOffline`. **The presence** (`0x1A73C8(state, buddy, plays SSX 3)`): the buddy's `LOCID`, `SSX3ID` and the strings `SZ1`–`SZ3`; not in SSX 3: the name, a space and the presence text fitted to `TextBuddyName`'s box (`0x3921D0`), the rest to `TextBuddyLocation`; else by `LOCID`: 0 `kT_279PresenceOnline`, 1 `…Offline`, 2 `…Lobby`, 3 `kT_279PresenceRoom` with the room (`SZ1`, `0x1B2618`), 4 `…News`, 5 `…Stats`, 6 `…Selecting`, 7 `…Challenging` with `SZ1`, 8 `…BeingChallenged` with `SZ1`, 9 `…Racing` with `SZ1`, 10 `…Messenger`. `fe_messenger_select` (`0x1A6C78`): `playerMenu` on an index.

**The scroll bar** (`fe_scrollbar_place` `0x1A5160(state, index, count)`): with an index within the count (count > 0), `ScrollButton` put at `ScrollVector`'s place, 2 to the left, and down by index × ((the vector's height − 15) ÷ (count − 1, or 1)); both shown.

**The read message popup**: constructor `fe_readmsg_new` (`0x1A77D8(…, message)`: the online base, vtable `0x467A58`, id 0x49, the message string `+0x6D0`, `+0x6E8` 1, `+0x6EC`–`+0x6F8` 1.0); its other methods (`0x1A7880` on) are outside this range.

## Corrections to other docs

- [frontend.md](frontend.md), *The options*: `0x188CC8` is the options menu's input (`+0x44`), not its transition in.
- [frontend.md](frontend.md), *The save screens*: the profile screen's answers (`0x18EEF0`) are 6 both or the thread by the card, 8 by the kind and `+0x220`, 9 the thread, the rest both (above); the device select's "chosen and misc" is chosen and Square.
- [frontend.md](frontend.md), *The credits*: the answers give the thread alone to chosen, Square and Circle; back gets both. The same slip ("back nothing") is in the sound and HUD answers' description (`0x18A8C8`, `0x18C2A8`): it is chosen (6) that gets nothing. (The port's code for the credits, sound and HUD answers is right; only its doc comments repeat the wording.)
- [frontend.md](frontend.md), *The options' screens*: the controller's `0x18C8F0` is its exit (`+0x2C`), as the same paragraph later says, not its start.
- [frontend.md](frontend.md)'s rows for this range (`0x180578`–`0x180F60`, `0x1850F0`, `0x186A78`–`0x187AA8` and the others marked skim) are superseded by the table below.

## For the port

- **The profile screen's answers** (`ssx3_hud::memcard`, `ProfileLoad::answer`, citing `0x18EEF0`): the port answers chosen with 1 or 0 (the sound alone, or nothing) and Circle (9) with both when a delete is allowed in a save; the game answers chosen with 0x101 or 0x100 by the card, and 9 always with 0x100. Ported 2026-10-12.
- **The rider details' cheat character greyed out**: the game's `fe_riderdetail_predraw` (`0x1835C0`) greys `Option_2` in the character setup's rider details when the character owns no extra character; ported 2026-10-12 beside the lodge's (`Option_3`, `0x1F43C8`).
- **The rider's front-end lines**: choosing a character (`+0xC20`) and leaving Equip Gear (`+0xC1C`) make the character setup speak the rider's line (`rider_view_speak` `0x1A0390` → `0x2A13D8` / `0x2A14A0`); ported 2026-10-12 (`ssx3_hud::rider_view::Views::ask_line`, `Speech::fe_rider_line`, `ssx3-game`'s `audio/speech.rs` `FrontEndSpeech`).
- The options menu keeps the last pad used (gp+0x3AC) for `gamemodule_load`'s replay path; not ported (replays aren't).
- The outfit cache's limits (10,000,000 bytes, 256 entries a character), its read order (by name) and its eviction aren't ported; the port's views load their files at once ([frontend.md](frontend.md), *The 3D rider view*, already a stand-in).

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x180578` | `fe_kbdscreen_new` | read | The name keyboard screen's constructor (vtable `0x46CDE0`); no caller. |
| `0x180648` | `fe_kbdscreen_set_text` | read | The text copied in, the cursor at its end. |
| `0x180688` | `fe_kbdscreen_left` | read | The key cursor one back, wrapping in its row; End to the right arrow without the space key. |
| `0x1806E8` | `fe_kbdscreen_right` | read | One forward, wrapping; the right arrow to End without the space key. |
| `0x180748` | `fe_kbdscreen_up` | read | A row up, skipping the digit row when it is off. |
| `0x1807D8` | `fe_kbdscreen_down` | read | A row down, skipping the digit row when it is off. |
| `0x180838` | `fe_kbdscreen_shift` | read | Capitals toggled (`+0xE4`). |
| `0x180848` | `fe_kbdscreen_mask` | read | The text as `*`s at `+0x12C`; no caller. |
| `0x1808B0` | `fe_kbdscreen_press` | read | The key pressed: a character, the arrows, space; the owner told 0x0C, or 0x0D for End. |
| `0x180A20` | `fe_kbdscreen_key_name` | read | `keyboard_` and the key's name. |
| `0x180B00` | `fe_kbdscreen_cursor_name` | read | `cursor_` and the key's name. |
| `0x180BD0` | `fe_kbdscreen_setup` | read | The labels, the highlights hidden, `cursor_A`, the text `mypro1` in `profilename`; no caller. |
| `0x180F60` | `fe_kbdscreen_input` | read | The vtable's `+0x24`: the moves, the press, R2's shift; the highlight moved. |
| `0x181470` | `fe_charselect_draw` | read | The base draw. |
| `0x182490` | `fe_cheatchar_setup` | read | `131cheat_char`, thread 0. |
| `0x1824F8` | `fe_cheatchar_object` | read | `6pics`, the arrows, `nametext`, `pic1`–`pic6`. |
| `0x182878` | `fe_cheatchar_ask` | read | Its answers. |
| `0x1828E0` | `fe_cheatchar_show_pics` | read | The six pictures from the first shown. |
| `0x182C78` | `fe_charsetup_exit` | read | The view off (`fe_charsetup_view_on(…, 0)`), the base exit. |
| `0x1835C0` | `fe_riderdetail_predraw` | read | `Option_2` greyed out while the character owns no extra character (`+0x50` 0). |
| `0x183618` | `fe_riderdetail_draw` | read | The base draw. |
| `0x183638` | `fe_riderdetail_update` | read | The base input, then `fe_charsetup_view_update`. |
| `0x183B78` | `fe_ubertrick_side_grabs` | read | The grabs' highlights and help shown. |
| `0x183C78` | `fe_ubertrick_side_tricks` | read | The tricks' highlights and help shown. |
| `0x183D78` | `fe_icon_fit_texture` | read | An icon sized to its texture × a scale (0.8 here) and shown, or hidden without one. |
| `0x183E50` | `fe_ubertrick_fill` | read | The trick rows, their boxes and the button line (as [frontend.md](frontend.md)). |
| `0x184590` | `fe_ubertrick_show_cost` | read | `cost_num` the trick's price, `have_num` the money. |
| `0x1846D8` | `fe_ubertrick_show_costs` | read | `cost_num`, `cost_text`, `have_num`, `have_text` shown or hidden. |
| `0x1847F0` | `fe_ubertrick_show_buttons` | read | `btext5` and `ps2sq` shown or hidden. |
| `0x184898` | `fe_ubertrick_show_tricks` | read | `To Execute info`, `Checkboxes`, `MenuTrick` and the three buttons shown or hidden. |
| `0x184A20` | `fe_ubertrick_setup` | read | `66ut_btnmap`, the view, the camera (fov 0.43633235), the textures, music screen 5. |
| `0x184BE0` | `fe_ubertrick_exit` | read | The view hidden, the base exit. |
| `0x184C28` | `fe_ubertrick_transition_in` | read | Entering again, the rows; never done. |
| `0x184C50` | `fe_ubertrick_start` | read | The grabs' side, `MenuMain` active, `MenuTrick` not, `uistate_start`. |
| `0x184CD0` | `fe_ubertrick_update` | read | The view's first pose once ready (anim 0x1B4, (−228, −205, 63), 62°), the input. |
| `0x1850F0` | `fe_ubertrick_object` | read | The grabs' names and slots, `done`, the two menus. |
| `0x185A48` | — | read | Its answers (no Ghidra function). |
| `0x185A88` | `fe_credits_new` | read | The credits (id 0x24). |
| `0x185AE0` | `fe_credits_destroy` | read | Vtable `0x46CD10`, the base destroy. |
| `0x185B08` | `fe_credits_setup` | read | `26credits`, `Menu0000` silent moves, the bitmaps hidden. |
| `0x185C10` | `fe_credits_start` | read | `TextScroll` 600 wide with the 160 `kT_CREDITS…` keys. |
| `0x185FB0` | `fe_credits_draw` | read | The scrolling lines, `~` pictures, `^` white lines, the wrap. |
| `0x186428` | `fe_credits_update` | read | The scroll by the speed, the input. |
| `0x186458` | `fe_credits_input` | read | Up and down change the speed (−8…8). |
| `0x1864E8` | — | read | Its answers: 6, 8, 9 the thread; else both (no Ghidra function). |
| `0x186520` | `fe_credits_event` | read | Back: the flow's back. |
| `0x186A78` | `fe_startcard_new` | read | The start-up card check: the base, the manager's callbacks. |
| `0x186B88` | `fe_startcard_destroy` | read | gp−0x1C38 cleared, the base's destroy. |
| `0x186BB8` | — | read | Its answers: 0x100 (no Ghidra function). |
| `0x186BC0` | `fe_startcard_setup` | read | `06cAutoload`, `mc messages` hidden. |
| `0x186C60` | `fe_startcard_update` | read | The base's update; idle or done: `exclam`'s anim stopped, `mc messages` hidden. |
| `0x186D08` | `fe_startcard_unformatted` | read | `kT_MEMOVNotFormattedPS2`, step 4. |
| `0x186DD0` | `fe_startcard_no_card` | read | `kT_MEMFENotDetectedStartUpPS2`, Yes and Retry, step 9. |
| `0x186FB0` | `fe_startcard_busy` | read | Phase ≥ 4 and no error. |
| `0x187000` | `fe_startcard_scanned` | read | The room check (state 0x17) or the next load; the slot's text. |
| `0x1871B8` | `fe_startcard_cancelled` | read | The base's cancel, result 6. |
| `0x1871F0` | `fe_startcard_msg_cleared` | read | The message cleared, the next phase. |
| `0x187218` | `fe_startcard_rescan` | read | The first port, state 0x36, the scans again. |
| `0x1872A0` | `fe_startcard_begin` | read | Phase 0, the mask −1, the settings' scan. |
| `0x1872E0` | `fe_startcard_load_next` | read | The settings' load, the profile's, or done. |
| `0x187388` | `fe_startcard_done` | read | Result 6; the FEModule made once. |
| `0x1873D0` | `fe_startcard_no_space` | read | `kT_MEMNoSpaceStartPS2`, Retry, step 0x14. |
| `0x187558` | `fe_startcard_finish` | read | After the settings, the profile's load; else done. |
| `0x1875F0` | `fe_startcard_answer` | read | The dialogs' answers. |
| `0x187718` | `fe_startcard_rows` | read | `mc messages` with the manager's status in its message states. |
| `0x187820` | `fe_startcard_load_profile` | read | Phase 5: the newest profile's load. |
| `0x187990` | `fe_startcard_load_settings` | read | Phase 4: the settings' load. |
| `0x187AA8` | `fe_startcard_step` | read | The scans' phases. |
| `0x187C80` | — | read | The start-up check's input: takes nothing (no Ghidra function). |
| `0x187C88` | `fe_autosave_new` | read | `122bAutosave`'s state (vtable `0x46B0E0`); no caller. |
| `0x187CC0` | `fe_autosave_setup` | read | Its screen, `+0x48` 0. |
| `0x187D28` | `fe_autosave_update` | read | After 240 ticks `TransitionOut` and closed. |
| `0x188870` | `fe_options_setup` | read | `18options`, `+0x48` 0, `+0x4C` 1. |
| `0x1888E0` | `fe_options_object` | read | The items' values. |
| `0x188CC8` | — | read | The options menu's input: the pad into gp+0x3AC; takes nothing (no Ghidra function). |
| `0x188CD8` | `fe_options_answer` | read | Its answers. |
| `0x189628` | `fe_optgame_start` | read | `uistate_start`. |
| `0x189648` | `fe_optgame_child_news` | read | The reset, the screen position, the calibration; committed. |
| `0x189990` | — | read | Its answers (no Ghidra function). |
| `0x1899A8` | — | read | Its pairs' answers (no Ghidra function). |
| `0x189D98` | `fe_optgame_refill` | read | The boxes from the word, the strings, the position, the screen mode. |
| `0x18A2D0` | `fe_optsound_setup` | read | `141advsettings`, the fill, the online rows. |
| `0x18A410` | `fe_optsound_child_news` | read | The reset: audio defaults, applied, refilled. |
| `0x18A8A8` | `fe_optsound_start` | read | `uistate_start`. |
| `0x18A8C8` | — | read | Its answers: chosen nothing, 9 the thread, else both (no Ghidra function). |
| `0x18A8F8` | — | read | Its pairs' answers (no Ghidra function). |
| `0x18B3B8` | `fe_optsound_fill` | read | The speakers, three sliders, DJ, arcade, the online switch. |
| `0x18BF30` | `fe_optsound_set_speakers` | read | The sound system rebuilt in the mapped mode, its settings kept. |
| `0x18C160` | `fe_opthud_setup` | read | `21hud_opt`, the fill. |
| `0x18C1D0` | `fe_opthud_start` | read | `uistate_start`. |
| `0x18C1F0` | `fe_opthud_child_news` | read | The reset: HUD defaults, refilled. |
| `0x18C2A8` | — | read | Its answers, as the sound's (no Ghidra function). |
| `0x18C4B0` | `fe_opthud_fill` | read | The current HUD item drawn and selected, the others hidden. |
| `0x18C6D8` | `fe_optcontrol_setup` | read | `22control`, the boxes, the rumbles off, the fill. |
| `0x18C8F0` | `fe_optcontrol_exit` | read | The rumbles off, the base exit. |
| `0x18C948` | `fe_optcontrol_child_news` | read | A child opening stops the rumbles; the reset: `newplayer_init`. |
| `0x18CD18` | `fe_optcontrol_answer` | read | 5 shows the row's layout; 6 nothing; 9 the thread. |
| `0x18CDE8` | — | read | Its pairs' answers (no Ghidra function). |
| `0x18CDF8` | `fe_optcontrol_fill` | read | Vibration and layout per player. |
| `0x18CF88` | `fe_optcontrol_show_layout` | read | The default or pro picture and text. |
| `0x18D2B8` | `fe_saveload_setup` | read | `25saveload`, thread 0. |
| `0x18D470` | — | read | Its answers (no Ghidra function). |
| `0x18D498` | `fe_saveload_child_news` | read | The new game's confirmation. |
| `0x18D828` | `fe_devselect_new` | read | The device select (id 0x21). |
| `0x18D8A0` | `fe_devselect_setup` | read | `120MCselect`, the titles and help by kind, the rows. |
| `0x18DE08` | `fe_devselect_answer` | read | Its answers. |
| `0x18DED8` | `fe_devselect_event` | read | Chosen, back, Square. |
| `0x18E1B0` | `fe_devselect_help_ok` | read | The OK help shown or hidden. |
| `0x18E2F8` | `fe_devselect_help_delete` | read | The delete help; `+0x220`. |
| `0x18E3A0` | `fe_devselect_help_select` | read | The select help; `+0x224`. |
| `0x18E4B0` | `fe_devselect_finish` | read | The flow's back once. |
| `0x18E548` | `fe_devselect_rows` | read | The card's rows and arrows. |
| `0x18EAD0` | `fe_profsel_new` | read | `05sel_prof`'s state (id 8); no caller. |
| `0x18EB10` | `fe_profsel_setup` | read | Its screen. |
| `0x18EB78` | `fe_profsel_event` | read | Colours on focus; the flow on chosen and back. |
| `0x18EE00` | `fe_profileload_setup` | read | `93profile_load`, the titles by kind. |
| `0x18EED0` | `fe_profileload_draw` | read | The base draw. |
| `0x18EEF0` | `fe_profileload_answer` | read | Its answers (corrected above). |
| `0x18EFA8` | `fe_profileload_help_ok` | read | The OK help. |
| `0x18F0F0` | `fe_profileload_help_delete` | read | The delete help. |
| `0x18F1A0` | `fe_profileload_help_select` | read | The select help. |
| `0x18F2B0` | `fe_profileload_rows` | read | The rows, by the list's state. |
| `0x18F2F0` | `fe_profileload_rows_card` | read | Six rows with names, dates and times; the arrows. |
| `0x18FA10` | `fe_profileload_rows_none` | read | The list turned on, or the rows greyed. |
| `0x18FCA8` | `fe_profileload_exit` | read | The base's exit, `+0x1A4` cleared. |
| `0x18FCD0` | `fe_profileload_save` | read | The profile's save started, the busy message. |
| `0x1902F8` | `fe_profileload_titles` | read | Everything hidden, the rows numbered, `onmenu` off. |
| `0x190578` | `fe_profileload_titles_save` | read | Save's titles and buttons. |
| `0x1906A8` | `fe_profileload_titles_load` | read | Load's titles and buttons. |
| `0x1907A0` | `fe_profileload_titles_new` | read | New profile's titles and buttons. |
| `0x194478` | `fe_brag_online_answer` | read | The quit question's yes: message 0xF9. |
| `0x1949B8` | — | read | The title's child news: empty (no Ghidra function). |
| `0x195360` | `fe_mainmenu_child_news` | read | The multiplayer mode popup's yes: the choice again. |
| `0x1955F0` | — | read | Bonus Material's answers (no Ghidra function). |
| `0x195618` | `fe_bonus_start` | read | `uistate_start`. |
| `0x195808` | `femodule_base_destroy` | read | The engine, the effects, the cache, the views destroyed. |
| `0x1958B8` | `fe_locale_new` | read | The locale object (vtable `0x46BBD8`). |
| `0x195928` | `fe_locale_destroy` | read | All files freed. |
| `0x195980` | `fe_locale_free_all` | read | The twenty slots freed. |
| `0x195A88` | `fe_locale_free` | read | One slot freed. |
| `0x195AD8` | `fe_locale_set_language` | read | The language's files loaded anew. |
| `0x195D88` | `fe_locale_leave_fe` | read | The `fe` and `tos` files freed. |
| `0x195E18` | `fe_locale_load_ov` | read | The game's set: the `ov` file. |
| `0x195E90` | `fe_locale_free_ov` | read | The `ov` files freed. |
| `0x195EF0` | `fe_locale_lookup` | read | A key's string in the current language, else a space. |
| `0x195FA8` | `fe_locale_find` | read | A key in any loaded file. |
| `0x196180` | `fe_audioopt_setup` | read | `140audio` or `142audio_pda`. |
| `0x196260` | `fe_audioopt_exit` | read | In a race the HUD's message 4. |
| `0x1962E0` | `fe_audioopt_transition_in` | read | Items hidden without a playlist. |
| `0x1963B0` | `fe_audioopt_start` | read | Those items shown greyed. |
| `0x196B40` | — | read | Its answers (no Ghidra function). |
| `0x196EB8` | `fe_radio_exit` | read | In a race the HUD's message 4. |
| `0x196F38` | `fe_radio_start` | read | The rows, playing, buttons and help for song 0. |
| `0x196F88` | `fe_radio_transition_in` | read | Entering again: arrows, buttons, help. |
| `0x196FD0` | `fe_radio_object` | read | Its objects. |
| `0x197808` | `fe_radio_answer` | read | Chosen, scrolled, preview. |
| `0x197B10` | `fe_radio_order` | read | Owned songs first. |
| `0x197BC0` | `fe_radio_show_rows` | read | Titles, boxes, arrows, count. |
| `0x197C00` | `fe_radio_show_titles` | read | The eight rows' titles. |
| `0x197CD8` | `fe_radio_show_boxes` | read | The eight rows' boxes. |
| `0x197DF0` | `fe_radio_show_arrows` | read | `arr_up`, `arr_down`. |
| `0x197EA8` | `fe_radio_show_playing` | read | The current song and artist. |
| `0x198150` | `fe_radio_show_count` | read | The playlist's count. |
| `0x198230` | `fe_radio_show_help` | read | The help line by the song. |
| `0x198378` | `fe_radio_show_buttons` | read | Buy, remove or add; the preview. |
| `0x1985E8` | `fe_radio_show_money` | read | The money. |
| `0x198628` | `fe_radio_show_free` | read | The free songs left. |
| `0x198AC0` | `fe_radio_song_title` | read | The music's title of a song. |
| `0x198AF0` | `fe_radio_song_artist` | read | The music's artist of a song. |
| `0x199180` | `fe_charequip_destroy` | read | Its requests and textures given back. |
| `0x199388` | `fe_charequip_exit` | read | The view's layer override cleared. |
| `0x19A218` | `fe_charequip_icons_wait` | read | The icons' arrival; no reference. |
| `0x19A4D0` | `fe_charequip_drop_preview` | read | The preview's request released. |
| `0x19A790` | `fe_charequip_view_drop` | read | The view's model files dropped; no reference. |
| `0x19AD50` | `fe_charequip_scroll_rows` | read | The rows shifted; no reference. |
| `0x19C8B8` | `boltidx_take_free` | read | A record off the free list. |
| `0x19C908` | `boltidx_prev` | read | The previous record. |
| `0x19C930` | `boltidx_next` | read | The next record. |
| `0x19C958` | `boltidx_index` | read | A record's index. |
| `0x19C970` | `boltidx_find` | read | Find (view, item), or make it. |
| `0x19CAA8` | `boltidx_free` | read | A record unlinked and freed. |
| `0x19CB70` | `boltidx_new` | read | The index table. |
| `0x19CB98` | `boltidx_reset` | read | All records free. |
| `0x19CC18` | `boltidx_texture` | read | (view, item)'s texture entry. |
| `0x19CC68` | `boltidx_set_texture` | read | Set or clear it. |
| `0x19CD20` | `boltidx_model` | read | (view, item)'s model entry. |
| `0x19CD70` | `boltidx_set_model` | read | Set or clear it. |
| `0x19CE28` | `boltcache_new` | read | The outfit cache (gp−0x1780). |
| `0x19CE58` | `boltcache_destroy` | read | Freed. |
| `0x19CEA0` | `boltcache_reset` | read | All entries cleared, the index table made. |
| `0x19CF78` | `boltcache_free_all` | read | All entries cleared, the table freed. |
| `0x19D038` | `boltcache_unpack` | read | A loaded file unpacked. |
| `0x19D178` | `boltcache_start_oldest` | read | The oldest queued file's load started. |
| `0x19D288` | `boltcache_tick` | read | Reads finished, the queue run. |
| `0x19D3E8` | `boltcache_free_entry` | read | An entry to reuse. |
| `0x19D460` | `boltcache_find` | read | An entry by name. |
| `0x19D4F0` | `boltcache_clear` | read | An entry emptied. |
| `0x19D5B0` | `boltcache_make_room` | read | Idle files dropped below 10,000,000 bytes. |
| `0x19D770` | `boltcache_evict` | read | Idle files dropped for a size. |
| `0x19D8F0` | `boltcache_start_load` | read | A file read at once or started. |
| `0x19DA48` | `boltcache_request` | read | A file asked for. |
| `0x19DC58` | `boltcache_release` | read | A file given back. |
| `0x19DD48` | `boltcache_cmp_models` | read | The queue's order for model files. |
| `0x19DE50` | `boltcache_cmp_textures` | read | The queue's order for textures. |
| `0x19DF58` | `boltcache_queue_models` | read | Model files stamped in name order. |
| `0x19E0A8` | `boltcache_queue_textures` | read | Textures stamped in name order. |
| `0x19E270` | `boltcache_ready` | read | An entry loaded. |
| `0x19E2E8` | `boltcache_data` | read | Its data when loaded. |
| `0x19E368` | `boltcache_take_data` | read | Its data handed over. |
| `0x19E408` | `rider_view_new` | read | A rider view. |
| `0x19E4D0` | `rider_view_destroy` | read | Reset, textures given back, freed. |
| `0x19E6B8` | `rider_view_find_bones` | read | The fourteen bones by name. |
| `0x19EBD8` | `rider_view_reset` | read | Model, anims, emitters and files released. |
| `0x19ECA0` | `rider_view_release_files` | read | Its outfit's files given back. |
| `0x19F420` | `rider_view_set_place` | read | The rider's place and quaternion, posed. |
| `0x19F450` | `rider_view_move` | read | The rider moved along its facing; no reference. |
| `0x19F580` | `rider_view_set_board` | read | The board's place and quaternion, posed. |
| `0x19F5B0` | `rider_view_move_board` | read | The board moved; no reference (holds five more unreferenced helpers). |
| `0x19F778` | `rider_view_anim_id` | read | The controller's current id; no reference. |
| `0x19F798` | `rider_view_anim_query` | read | `0x3127D8` on the controller; no reference. |
| `0x19F8B0` | `rider_view_find_texture` | read | A texture record by name. |
| `0x19FAB0` | `rider_view_drop_models` | read | Model files given back but type 6's. |
| `0x1A0390` | `rider_view_speak` | read | The rider's front-end line. |
| `0x1A03F8` | `rider_views_new` | read | The two views. |
| `0x1A0458` | `rider_views_destroy` | read | Both reset and destroyed. |
| `0x1A04D0` | `rider_views_load` | read | Their players 0 and 1. |
| `0x1A0500` | `rider_views_release` | read | Both reset. |
| `0x1A0570` | `rider_views_nth` | read | A view's address. |
| `0x1A1D88` | `femodule_destroy` | read | The online objects, then the base's destroy. |
| `0x1A2B38` | `fe_anims_load` | read | `fe.afl` from `anm.big` as anim bank 0. |
| `0x1A2BF8` | `fe_anims_release` | read | The bank released. |
| `0x1A2E58` | `feuisound_new` | read | `FEUISound`. |
| `0x1A2E90` | `feuisound_play` | read, ported | UI sound ids to `fe_sound` 0–4 (`ssx3-game`'s `audio::fe_ui_sound`). |
| `0x1A2F70` | `ovuisound_new` | read | `OVUISound`. |
| `0x1A2FA8` | `ov_ui_sound_play` | read | UI sound ids to `fe_sound` 9–13. |
| `0x1A3088` | `fe_mpselect_new` | read | `86sel_multi`'s state (id 22); no caller. |
| `0x1A30C8` | `fe_mpselect_setup` | read | Its screen. |
| `0x1A3130` | `fe_mpselect_object` | read | `1` 0, `2` 1. |
| `0x1A3198` | `fe_mpselect_event` | read | The flow on chosen and back. |
| `0x1A3290` | `fe_mpcircuit_setup` | read | `108cct_select`, `ListBox` across and wrapping, filled by an empty function. |
| `0x1A3338` | — | read | Its object hook: empty (no Ghidra function). |
| `0x1A3340` | `fe_mpcircuit_start` | read | The selected choice's thread, `uistate_start`. |
| `0x1A34D8` | — | read | The list's fill: empty (no Ghidra function). |
| `0x1A34E0` | — | read | Empty; `0x1A34E8` beside it returns −1 (no Ghidra functions). |
| `0x1A34F0` | `fe_peaks_locked_max` | read | The most locked peaks of the two slots; no reference. |
| `0x1A35C8` | `fe_async_open_bigfile` | read | `data/ui/mapgfx.big` opened. |
| `0x1A3620` | `fe_async_destroy` | read | Closed, freed. |
| `0x1A3680` | `fe_async_init` | read | The five slots cleared. |
| `0x1A3830` | `fe_async_request_session` | read | A session's picture asked for. |
| `0x1A3C88` | `fe_async_drop_all` | read | Every slot's texture and buffer freed at once. |
| `0x1A3E00` | `fe_messenger_new` | read | EA Messenger (id 0x46). |
| `0x1A3E68` | `fe_messenger_set_presence` | read | Presence 10, in Messenger. |
| `0x1A3ED8` | `fe_messenger_destroy` | read | The list and strings freed. |
| `0x1A3FA0` | `fe_messenger_setup` | read | `279EAMessenger`, the list, the rows. |
| `0x1A4018` | `fe_messenger_update` | read | The rows every 60 ticks. |
| `0x1A4078` | `fe_messenger_help` | read | Its help popup's lines. |
| `0x1A41A8` | `fe_messenger_input` | read | L1: to the pending entry. |
| `0x1A41F8` | `fe_messenger_object` | read | Its objects. |
| `0x1A4338` | `fe_messenger_answer` | read | Scrolled: the rows. |
| `0x1A4368` | `fe_messenger_event` | read | Focus, chosen, back, Circle (find), Enter. |
| `0x1A46A8` | `fe_messenger_buddy_kind` | read | A name's kind (0, 1, 2). |
| `0x1A4778` | `fe_messenger_list_index` | read | The first shown + the row. |
| `0x1A4788` | `fe_messenger_keyboard_done` | read | The find, or the message sent. |
| `0x1A4848` | `fe_messenger_find` | read | The name checked and searched. |
| `0x1A4960` | `fe_messenger_found_answer` | read | The found persona's popup. |
| `0x1A49D8` | `fe_messenger_popup_answer_b` | read | A buddy popup's buttons. |
| `0x1A4B58` | `fe_messenger_popup_answer_c` | read | Another buddy popup's buttons. |
| `0x1A4C90` | `fe_messenger_child_news` | read | Popups 0x809, 0x80B, 0x80C. |
| `0x1A4D20` | `fe_messenger_user_found` | read | `kT_POPUP279UserFound`. |
| `0x1A4DC8` | `fe_messenger_self` | read | `kT_279LookingForSelf`. |
| `0x1A4E60` | `fe_messenger_find_error` | read | The search's errors. |
| `0x1A4FE8` | `fe_messenger_net_error` | read | A network error during the search. |
| `0x1A5048` | `fe_messenger_message` | read | The buddy server's messages. |
| `0x1A5160` | `fe_scrollbar_place` | read | `ScrollButton` along `ScrollVector`. |
| `0x1A52E8` | `fe_messenger_next_pending` | read | The first pending message or challenge. |
| `0x1A5488` | `fe_messenger_list_clear` | read | The list emptied. |
| `0x1A5510` | `fe_messenger_list_add_online` | read | Buddies added. |
| `0x1A5708` | `fe_messenger_list_has` | read | A name in the list. |
| `0x1A57A0` | `fe_messenger_list_find` | read | A name's index. |
| `0x1A5838` | `fe_messenger_list_find_str` | read | A string's index. |
| `0x1A58D0` | `fe_messenger_list_build` | read | Senders, online, others, offline. |
| `0x1A5FF0` | `fe_messenger_focus_row` | read | One row's `ps2X` shown. |
| `0x1A60A8` | `fe_messenger_show_buddy` | read | The focused buddy's name and presence. |
| `0x1A6400` | `fe_messenger_row_icon` | read | Message, blocked or challenge icon. |
| `0x1A6650` | `fe_messenger_row_text` | read | A row's name and value. |
| `0x1A66E0` | `fe_messenger_row_colour` | read | A row's overlay colour. |
| `0x1A69B0` | `fe_messenger_refresh` | read | The fifteen rows. |
| `0x1A6C78` | `fe_messenger_select` | read | `playerMenu` on an index. |
| `0x1A6CD8` | `fe_messenger_show_next` | read | The next-pending icons. |
| `0x1A6EA8` | `fe_messenger_list_prune` | read | Unknown names removed. |
| `0x1A6FA8` | `fe_messenger_query_buddies` | read | Buddies asked; no reference. |
| `0x1A71E8` | `fe_messenger_row` | read | A row's icon and text. |
| `0x1A73C8` | `fe_messenger_show_presence` | read | A buddy's presence text. |
| `0x1A77D8` | `fe_readmsg_new` | read | The read message popup (id 0x49). |
