# The front end, second half: online play, event lists, the gallery, dialogs

The second half of the front end's code, `0x1B8C80`–`0x1E0000` (the `ui-screens` area; PLAN.md Phase A, first pass, 2026-10-06): 805 functions. Read: the reward gallery and its six kinds, the poster preview and the movie player, the trophy rooms (mountain, peak, trophy, rewards), the career goals' texts, the generic popup and its description, the on-screen keyboard, the buy popup, the memory card base state (its binding to the memory card manager, its messages, its answers), the screen position, THX and reset-options screens. Skimmed by families: online play (accounts, login, the lobby, quick matchup, stats, news, quick messages), the popup's layout code, the online debug menus, the compiler's out-of-line constructors and destructors. The framework under all of this (states, screens, elements, the stack) is in [ui.md](ui.md); the front end module, its factory and the first half's states are not covered here.

**Event and course lists** (`EventList`, `CourseList`) belong to the online stats screen (`249Stats`, leaderboards fetched from the server), not to an offline event select; they are skimmed with online play below.

## Common ground

The states here are of two families, both built on `uistate_new` ([ui.md](ui.md), *States and the stack*):
- **Front end states** (32-entry vtables `0x467C90`–`0x46AA98`, sharing the first half's base methods `0x1A8808`, `0x1A8860`, `0x1A8BC0`, `0x1A89E8`, `0x1AABA0`, `0x1AA9E8`): `+0x24` setup (loads its screen), `+0x64` update, `+0x8C` a child's news, `+0x94` an object made, `+0x9C` an element event, `+0xCC` show help (a help popup, below), `+0xFC` a message by code (online events: `0xEF`, `0xF3`), `+0x104`, `+0x10C`.
- **Lighter states** (24-entry vtables `0x469228`–`0x46C900`, base methods `0x186588`, `0x186618`): the gallery, the rooms, the popups, the keyboard. Same slots up to `+0xA4`, then their own.

**The factory.** The UI engine's first word is its owner, the front end module, whose vtable sits at its `+0x04`: `+0x24(owner, caller, id)` builds the state a caller asks for by an id of the caller's own (the rewards room passes a gallery kind, the mountain room a peak), and `+0x2C(owner, caller, arg)` builds the state to go back to. The result replaces the caller on the stack (`uistack_push_replace`). Which state each id gives is decided in the module (first half). `0x1A1D08(owner, slot)` gives a player slot's pad mask, kept at the state's `+0x15`.

**News codes** a child sends its parent (`+0x8C`): `0x15` opened, `0x16` closed (as in ui.md); from a popup, `0x0F` + n button n chosen, `0x14` backed out; from the keyboard, `0x0D` done and `0x0E` cancelled (sent to the popup that opened it, through its `+0x9C`).

**UI sounds** (the engine's sound object, `+0x14(id)`): 1 a move, 2 a move up or down in a grid, 3 back, 4 refused, 5 help, 6 accepted.

**Input tests** on the input event (its vtable): `+0x2C` accept (X), `+0x34` back (Triangle), `+0x8C`/`+0x94` up/down, `+0x9C`/`+0xA4` left/right (by how the grids use them), `+0xCC`/`+0xDC` two shoulder buttons (page forward/back in the gallery), `+0x3C` another face button, `+0x14C`/`+0x154`/`+0x15C` a USB keyboard's key waiting, its key code, its character.

**Text values.** Popups and descriptions carry texts as (type, value) pairs: 0 none, 1 a wide string, 2 a plain string, 3 a string key's hash (shown as its localised text). `fe_text_to_string` (`0x1C8130`) turns one into a plain string; a missing key gives `String %08x`.

## The popup (`popup`, `Confirmation Popup`)

The generic message box of the whole front end: 0x360 bytes (the nested confirmation's allocation is tagged `Confirmation Popup`), `fe_popup_new` (`0x1C5930`, vtable `0x46C818`; `0x46C4D0` is the memory card's derivative, below). Its caller fills the **description** inside it (`PopupDesc`, at popup `+0xBC`, vtable `0x46C8E8`) and pushes it as a child:

| Desc offset | |
|---|---|
| `+0x00` | the button count; −1 a text entry field instead |
| `+0x04` | the message (type, value) |
| `+0x24` + 8n | button n's label (type, value; `popupdesc_set_button_key` `0x1C5808` sets a string key, `0x1C57C8`/`0x1C57E8` the other forms; 106 callers) |
| `+0x54` + 12n | button n's confirmation (type, value, extra): when set, choosing the button opens a nested Yes/No popup with this as its message |
| `+0x90` | a mode for the pad glyphs (`+0x314`; non-zero: `0x1C9D18` places them) |
| `+0x94`, `+0x98` | to the state's `+0x18` and `+0x2C0` |
| `+0x9C`–`+0xA4` | a position |
| `+0xA8` | back allowed |
| `+0xAC` | the default button |
| `+0xB0` | the box width (0: 472 px, or 300 when `+0xBC` is set) |
| `+0xC0` | opens animated |
| `+0xC4` | the text field's maximum length (63 by default) |

**The layout, read further 2026-10-11 (not ported; the lodge's questions still use the buy popup's screen):** the screen is `popup` (`fe_popup_setup`, `0x1C5B40`, with its thread 0, `+0x2B8` = 1), whose vectors all load with zero points: the layout gives them every point. `0x1C6278` keeps the pieces and their loaded places: `whitefg` (`+0x48`, place `+0x188`, its points into `+0x1F4` through the vector's `+0xA4`), `redbg` (`+0x4C`), `grey background` (`+0x64`), `Big outline` (`+0x54`), `Big shape` (`+0x50`), `Small outline` (`+0x5C`), `Small shape` (`+0x58`, points `+0x218`), `Shadow` (`+0x60`), `black bg` (`+0x68`), `Menu0000` (`+0x6C`), `buttons` (`+0x70`), `popupText` (`+0x74`), `popupTitle` (`+0x7C`), `popupPost` (`+0x78`), `EnterTextBox` (`+0x80`), `TextBoxPair` (`+0x88`), `StaticTextBoxLabel` (`+0x84`), `EnterBackground` (`+0x8C`, points `+0x20C`), `Option0`–`Option4` (`+0x90`…). `fe_popup_layout` then copies the description (`+0x18`, `+0x2C0`, `+0x310`, the button count `+0x30C`, `+0x2C8`, `+0x2CC`), the box's starting size `+0x260` = (the width, 0; 472 or with `+0x2CC` 300), the five button labels, the position; then the title (`0x1C86C0`: shown with its text, its size measured, `0x1C8368`, the box grown by it, `0x1C9BB0`: the width the widest, the height the sum, plus 5; with `+0x2CC` its alignment 0x11, `0x1C8978`), the message (`0x1C72A0`), the buttons (`0x1C73D0`: `Menu0000` wraps for 0 or 1 buttons; the unused options hidden and passed over; each used one given its label, measured and added, the widest kept at `+0x29C`; plus 10), `0x1C87A0`, `0x1C8910`, `0x1C7088`, the pad glyphs (`0x1C9D18`), the opening (`0x1C6730`), `0x1C7C68` and the text field (`0x1C7EF8`). A text's description (`0x1C8098`): 0 empty, 1 a string, 2 raw, 3 a key; measured (`0x1C8368`) at its scale × its base scale, a missing key as `%x`. `0x1C8978` sets a text's alignment (flag bits 13–18) and moves it by half its width for alignments 9–10 and 17–18. Left to read: `0x1C87A0`, `0x1C8910`, `0x1C7088`, `0x1C9D18`, `0x1C6730`, `0x1C7C68`, `0x1C7780` (the size applied to the pieces' points), `0x1C93F8`, `0x1C7138`, `0x1C9828`, `0x1C6D78`, `0x1C8670`.

`fe_popup_layout` (`0x1C6B50`, at the transition in) builds the box from it: the pieces (`whitefg`, `redbg`, `grey background`, the big and small outlines and shapes, `Shadow`; `0x1C6278`), the message wrapped to the width, the buttons with their pad glyphs (`ps2x`, or `ngca` on the GameCube build; `0x1C5F68`, `0x1C9D18`), the text field. **The transition in** (`fe_popup_trans_in`, `0x1C5C78`): when animated, the box grows linearly from a start size to its size over n frames, n the frame of the screen's `Start` thread (25 when it has none, never 1).

**Its events** (`fe_popup_event`, `0x1CA2E0`): select on button n sends the parent `0x0F` + n, or, when the button has a confirmation, opens the nested Yes/No popup (`fe_popup_open_confirm`, `0x1C9BE0`: same class, two buttons `kT_CMNYes`/`kT_CMNNo`); select on the text field opens the keyboard (below) with the field's maximum length; back, when allowed, sends `0x14`; the keyboard's done (`0x0D`) copies its text into the popup's string and, when the field checks its fit, `fe_text_fit_entry` (`0x1CA6E8`, `checkAndFixTextEntry`): while the text plus `...` is wider than the field's box less 1 px at the field's scale, the last character goes; a cut text gets `...` appended. Other events go to the parent's `+0x9C`.

## The on-screen keyboard (`Fullkeyboard`, `cKeyboardPopup`)

0x444 bytes, `fe_keyboard_new` (`0x1CB078(…, parent, flags, pads)`, vtable `0x46BB08`), opened by the popup's text field and by states directly (8 callers).

| Field | |
|---|---|
| `+0x54` | clear on the first key |
| `+0x58` | space allowed only after a character |
| `+0x5C` | done |
| `+0x60`, `+0x64` | maximum length (63), minimum length (Enter is disabled below it) |
| `+0x68`, `+0x6C` | caps lock (starts from a USB keyboard's state, gp+0x318 `+0x88` bit 1), shift |
| `+0x74` | the text (up to 64 bytes) |
| `+0x134`, `+0x138`, `+0x13C` | the cursor, a mark, the text's end |
| `+0x140` | the key under the cursor (starts on `Q`, 29) |
| `+0x148`, `+0x298` | each key's enabled flag, lower and upper layer (`fe_keyboard_set_key_enabled` `0x1CE410(key, on, layer 0/1/2 both)`; `fe_keyboard_key_enabled` `0x1CE5A8` reads the current layer: upper when caps, flipped by shift; on the digit row, keys 15–26, shift alone decides) |
| `+0x43C` | the layout: 0 `regular`, 1 `compact` (the default), 2 `expanded` |

**The keys** are an 84-cell grid, 14 × 6, described by two strings (`0x440F90` unshifted, `0x440FE8` shifted; `@` a named key, `*` a cell covered by a wide neighbour): row 0 Esc (0) and F1–F10 (4–13); row 1 `~`, the digits, `-`, `=`, Backspace (27); row 2 Tab (28), `Q`–`P`, `[`, `]`, `\`; row 3 Caps (42), `A`–`L`, `;`, `'`, Enter (55); row 4 Shift (56), `Z`–`M`, `,`, `.`, `/`, Up (69); row 5 Clear (70), Space (75), Left (76), Down (79), Right (83). The keys' elements are named from `cursor_`/`keyboard_` and the key (`0x1CD120`: `back`, `caps`, `Lshift`, `clear`, `arrLeft`, `arrRight`…); their labels are `kT_POPUPKeyboard…` (`0x1CD9E8`).

**Input** (`fe_keyboard_input`, `0x1CDBE0`): the directions move the cursor across the grid (`0x1CB548`, `0x1CB698`, `0x1CB838`, `0x1CB9F8`: left, right, up, down; how they step over covered cells is not read); accept presses the key; back closes it and sends the parent `0x0E` (sound 6); the shoulder buttons toggle caps and shift; `+0x3C` opens the keyboard's help popup (six lines: navigate, caps lock, shift, select, cancel), online only (gp−0x1680 = 1) and when no other popup is up. A USB keyboard's keys map onto cells: Backspace, Tab, Enter, Shift, Caps Lock, Esc and the arrows to their cells, F1–F10 to cells 4–13, a printable character to its cell (`fe_keyboard_find_char`, `0x1CC730`; `` ` `` becomes `~`) when that key is enabled; then it is pressed. Sound 1 for every handled key.

**Read again 2026-10-11 and ported** (`ssx3_hud::keyboard`, the rider details' nickname). Corrections and details:
- **The layers.** `fe_keyboard_key_enabled` reads the array at `+0x148` when caps lock and shift differ (on the digits' row, 15–26, when shift is off), else `+0x298`; `fe_keyboard_set_key_enabled`'s layer 0 is `+0x148`, 1 `+0x298`, 2 both. The labels (`fe_keyboard_refresh`, `0x1CD750`) and the typed character (`fe_keyboard_type_key`, `0x1CC810`) take the same test: the `+0x148` side shows `0x440F90`'s character (capitals and digits), the other `0x440FE8`'s. Caps lock starts on (`+0x68` = 1, unless a USB keyboard object, gp+0x318, gives its lock's state), so a pad-only keyboard types capitals.
- **The defaults** (`fe_keyboard_default_keys`, `0x1CE2F0`): every key but the covered cells, Tab, `\` (41), Up and Down; Space only with a text when `+0x58`; then Esc and F1–F10 off (`fe_keyboard_set_top_row`, `0x1CE4B0(…, 0)`). `+0x140` starts on 0x1D (`Q`) and `+0x434` on 0x2B, `+0x420` (close on Enter) 1, `+0x43C` 1.
- **The nickname** (`fe_riderdetail_event` with 8, `fe_lodgerider_event` with 14): `fe_keyboard_new(…, parent, 0, pads)` (0xF from the character setup, the state's own from the lodge), the cursor on Enter (`+0x140` = 0x37), **eight characters at most** (`fe_keyboard_set_max` `0x1CD0D0`, held to 0–63), Space on and `+0x58` set, the shifted digits off (`0x1CE450(…, 1)`: keys 15–24 on the `+0x298` side), and `~ [ ] ; ' - = , . /` off; pushed as a child; the slot's name given (`fe_keyboard_set_text`, `0x1CB460`: the text, the cursor and the window's end at its length, the window's start 0, Space and Enter by it, the labels, and once set up the text shown).
- **The screen** (`fe_keyboard_setup` `0x1CB1E8`: `Fullkeyboard` with its thread 0; `fe_keyboard_object` `0x1CB310`: `HelpGroup` hidden but online, `back_com`, `back_exp`, `back_reg` kept). The element of a key (`fe_keyboard_key_name`, `0x1CD120`) is `keyboard_` (its label) or `cursor_` (its back: a vector, kind 0x18, whose colour set through vtable `+0x5C`, `0x3A2EE8`, colours each of its vertices too, × 255 cut to a whole number; ported 2026-10-11, `Screen::set_colour`) and the key's name: `ESC`, `Q1`–`Q10` for F1–F10, `back`, `tab`, `caps`, `enter`, `Lshift`, `arrUp`, `clear`, `space`, `arrLeft`, `arrDown`, `arrRight`, else its character in `0x440F90`. **The labels** (`0x1CD750`): a named key's (`fe_keyboard_named_label`, `0x1CD9E8`) its `kT_POPUPKeyboard…` key (Esc and the F-keys hidden in the compact layout; Caps Lock and Shift always white), the others their character on the layer shown, white (`0x4C61C8`, (1, 1, 1, 1)) when enabled else `0x4C61B8` (0.4, 0, 0, 0); each key's cursor shown below the top row in the compact layout, else drawn in `0x4C61F8` (0.3, 0, 0, 0); the current key's cursor `0x4C61E8` (1, 0, 0, 0) (the colours `fe2_static_init` sets).
- **The transition in** (`fe_keyboard_trans_in`, the first call; later calls say done): set up (`+0x41C`), caps lock on, shift off, the text emptied unless one was given, the window and cursor at 0, the labels; the layout's back shown and its thread (`regular`, `compact`, `expanded`) played alongside; `CharacterCursor`'s box (`+0x400`) and place (`+0x40C`) and `EnterValue`'s box (`+0x3F4`) and place plus `Name bar`'s (`+0x3E8`) kept; `ExtendCursorLeft` and `Right` hidden; the given text set again; `StaticValue` the static text (empty here; `fe_keyboard_set_static` `0x1CCF48`); the cursor placed. Done. **The start** (`fe_keyboard_start`, `0x1CD338`): a cursor on the longest text's end goes back one; the cursor placed. **The transition out** (`0x1DE320`, not a function in Ghidra) answers done at once; the end is the base's. **The update** (`fe_keyboard_update`, `0x1CB250`): the input, then online checks. **Events** (`fe_keyboard_event`, `0x1CB2D8`): chosen or back on an element close it.
- **Moving** (`fe_keyboard_left` `0x1CB548`, `_right` `0x1CB698`, `_up` `0x1CB838`, `_down` `0x1CB9F8`): a press records the key and direction (`+0x434`, `+0x430`: 0 up, 1 down, 2 left, 3 right); after the opposite move it goes back to that key (left at once; right, up and down when the hint `+0x144` is 2 or 0 and the key is enabled). Else left and right step a key (a row's end wrapping to its other end) past covered cells; up and down a row (14 cells, the top and bottom rows wrapping), past covered cells left (up) or right (down), with special cases: up from F2–F5 to Space, F6–F7 to Left, F8–F9 to Down (`0x1CBBB8`); up from the digits, with Esc on, `2`–`3` to F1 and `4` to F2, else `~`–`7` to Space, `8` to Left, `=` to Right, `9`–`0` to Down (`0x1CBDF8`); up from Left or Down to `/` (`0x1CBF68`); down from F1 to `2`, F2 to `4` (`0x1CBC90`); down from Left to F6 (Esc on) or `8`, from Space to `5` (`0x1CBD30`); down from `Z`–`.` to Space and from `/` to Left (`0x1CC008`); a special case's key off, a column walk by 14 to an enabled key (`0x1CC128`, `0x1CC188`, `0x1CC1D8`, `0x1CC0D8`). A plain step that lands on a key off moves again, and the hint becomes the other layer's (the layer before the move flipped) when that layer has it; landing on a key on, the hint is 2.
- **The input** (`fe_keyboard_input`, the state's `+0x44`, which takes every button): Circle nothing; the current key's cursor dimmed (gp−0x58F8, 0.3); left, right, up, down, Cross; Square opens the help online only; Triangle closes it and tells the parent `0x0E` (sound 6); R1 caps lock, L1 shift (the input's `+0xCC`, `+0xDC`: `UIRShift1` and `UILShift1`, checked 2026-10-11 against `input_map_names`), each toggling its flag and labelling the keys again (`0x1CD750`; ported 2026-10-11); a USB key; the new current key's cursor (1, 0, 0, 0); the sound 1 for anything handled.
- **The text.** `fe_keyboard_insert_char` **writes over** the character at the cursor (no insertion), or at the end appends, the cursor moving on but held on the last place. Backspace at the end takes the last character (at a window start equal to the cursor it only resets the window's start to 0); before the end it removes the one before the cursor, pulling the window's start back with it. Left at the window's start moves the window too; Right stops at the end. **The window** (`fe_keyboard_fit_window` `0x1CC920`, then `fe_keyboard_show_text` `0x1CC890`): the text from the window's start to its end measured in `EnterValue`'s font at its scale (`fe_keyboard_font_scale` `0x1CE510`: the font's scale × the element's); the room is the box's width, less the cursor's with the cursor at the end (unless that overflows while moving left); while too wide the start moves on (moving left, the end back); while there is room past the cursor's width and the end is short of the longest text, the end moves on; `ExtendCursorLeft` shown with text before the window, `ExtendCursorRight` with text after it; `EnterValue` the window's text (`*`s with `+0x70`). **The cursor** (`fe_keyboard_place_cursor`, `0x1CCC78`): as wide as the character under it (its own box at the end), at `EnterValue`'s place plus the width of the window's text up to the cursor, its own height and depth.
- **Closing**: Enter with `+0x420` closes it, sets `+0x5C` and calls the parent's `+0x9C(0, 0x0D)`; Esc and Triangle `0x0E` (the rider details pass over both, `param_2` being 0); when it has gone (news 0x16), the rider details (`fe_riderdetail_child_news` `0x183668`, the lodge's `0x1F4150`) take a child of id 0 with `+0x5C` set and a text into the slot's name (`0x147138`) and commit NewPlayer.

**A key press** (`fe_keyboard_press`, `0x1CC228`): with clear-on-first-key set, any key but Enter and Clear clears the text first. Esc closes (`0x0E`); F1–F10 append quick message n (`fe_keyboard_quick_message`, `0x1CE628`: the custom text from the options, backend interface 4 `0x14F718`, else the default's string key `0x14F6E8`, cut to the room left); Backspace deletes before the cursor; Caps and Shift toggle; Enter closes and sends `0x0D`; Clear empties the text; Space inserts a space when enabled; Left and Right move the cursor (not past the maximum length − 1); Tab, Up, Down do nothing; any other key types its character at the cursor (`fe_keyboard_insert_char`, `0x1CC668`). Afterwards shift releases (unless Shift was the key), Space is enabled only with text when `+0x58` says so, and Enter only once the text reaches the minimum length.

## The buy popup (`139buy_popup`, `cUIStateBuyPopup`)

0x70 bytes, id 7, `fe_buypopup_new` (`0x1CABF0`, vtable `0x46C748`). Its description at `+0x48`: the cost, the money held, song credits left, the item's name and type (text values), the question. Shown (`fe_buypopup_object`, `0x1CACE0`): `question`, `item name`, `item type`, `cost_answer` and `you have_answer` as money (`0x198B28`), or, when credits are left, `credits remain` with `group credit` instead of `group cash`. Choosing the menu item named `yes` sets `+0x6C`; the opener reads it when the popup closes (news `0x16`). The description setters, one per thing sold: a reward (`buydesc_set_reward`, `0x1CAA60`: `kT_OVRCMNBuyItem`, the kind's label `kT_OVRCMNPosterColon` … `kT_OVRCMNCheatCharColon`), a song with a credit (`0x1CA948`), a music track (`0x1CA9C8`, `kT_16BuyMusicTrack`), an item (`0x1CAB58`), an uber trick (`0x1CAFA0`), attributes (`0x1CB008`).

## The reward gallery (`129 rewardgallery`)

Where the career's unlockables are viewed and bought: one state class per kind on a shared base (`fe_gallery_new`, `0x1CEEE8`, id 0x2F, base vtable `0x46A008`):

| Kind | Constructor | Vtable | Rewards section ([rewards.md](../formats/rewards.md)) | Icons |
|---|---|---|---|---|
| 3 posters | `0x1D1170` | `0x469E88` | 3 (`0x157320` the count) | `data/char/rwrdps2.big\|poster_icon.ssh` |
| 4 trading cards | `0x1D1310` | `0x469D08` | 4 (`0x157340`) | `…\|tradingcard_icon.ssh` |
| 5 art | `0x1D14A8` | `0x469B88` | 5 (`0x157360`) | `…\|gallery_icon.ssh` |
| 6 videos | `0x1D1640` | `0x469A08` | 6 (`0x1573A0`) | `…\|video_icon.ssh` |
| 7 toys (figures) | `0x1D17D8` | `0x469888` | 7 (`0x157380`) | `…\|toy_icon.ssh` |
| 8 cheat characters | `0x1D1970` | `0x469708` | 8 (`0x1573E0`) | none: the face texture named by the record's `+0x04`, from the `.LUI` |

| Field | |
|---|---|
| `+0x44`, `+0x50`, `+0x54` | the player slot, its character, the character's money |
| `+0x48` | flags: 1 the rewards file not loaded yet, 2 loaded (the list built), 4 icons loading, 8 icons ready |
| `+0x4C` | the kind |
| `+0x58`, `+0x5C` | 4 rows, 8 columns on screen |
| `+0x60`, `+0x64` | the list's rows (⌈count / 8⌉), the first row shown |
| `+0x68` | the count listed (every reward of the kind, owned or not) |
| `+0x78`, `+0x7C` | the icons: count, 12-byte slots (a 4-character name, the texture) |
| `+0x8EC` | the icon file's load request |
| `+0x8F0` | **the peak where buying is possible**: 1–3 when opened from a lodge (the player's place, `0x146D98`: `0x11`–`0x12` peak 1, `0x13`–`0x14` peak 2, `0x15` peak 3, else 1), −1 from the main menu |
| `+0x8F8`–`+0x920` | elements: the select bar, the focused cell, `helptext`, `Page of text`, `reward name`, `reward cost`, `you have amount`, `num_rewards`, `max_rewards`, the arrows |
| `+0x924`, `+0x9A4` | the cells' icons `ic_R_C` and backgrounds `bg_R_C` (4 × 8) |
| `+0xA24`, `+0xA28` | the kind's records in the rewards table, pointers to each |

**Setup** (`fe_gallery_setup`, `0x1CF0F8`): the screen, the icon slots emptied, the rewards checked (`fe_gallery_check_rewards`, `0x1D01C8`: when the rewards file isn't in, it asks the back end to load it, `0x156A80`, and the update polls, `fe_gallery_poll_rewards` `0x1D0280`; once in, the kind builds its list, `+0xE4`), the icon file requested through the front end's loader (`fe_gallery_load_icons`, `0x1CFEA8`; kinds without one are ready at once). The update polls the icons (`fe_gallery_poll_icons`, `0x1CFF58`; `fe_gallery_upload_icons` `0x1D0040` uploads each image of the `.ssh` under its 4-character name), then runs the input. When both are in, the focus goes to the first cell and the page fills.

**A cell** (`fe_gallery_fill_row`, `0x1D08D8`, per row of `fe_gallery_fill_page` `0x1D0B48`): past the count, hidden; an **owned** reward (`fe_gallery_owned`, `0x1D0638` → `0x1574D8(slot, character, kind, index)`) shows its icon (for posters and the like the icon named by the first four characters of the record's code, `+0x08`; `fe_gallery_icon_by_name` `0x1CFE18`); an unowned one shows `dollar sign` when it can be bought here (opened from a lodge on the reward's peak, the record's byte `+0x0E`) and `questmark` otherwise. The page fill also places the select bar on the focused cell (`fe_gallery_place_cursor`, `0x1D0F78`, by the spacing measured at the start between the first cell and the bar), sets the arrows (up when scrolled, down when rows remain below; `fe_gallery_arrows` `0x1D10F0`), "Page n of m" by four rows (`fe_gallery_page_text`, `0x1D0C10`; `R1_ps2`/`L1_ps2` shown with more than one page), the counts (`0x1D0F00`) and the focused reward's name and cost (`fe_gallery_item_text`, `0x1D0D78`: the cost, the record's `+0x0C` × 10, only when above 0 and not owned).

**Moving** (`fe_gallery_input`, `0x1CF2B8`), with the focus at row r, column c of the view: left c − 1 (wrapping to 7); right c + 1 (wrapping to 0, and to 0 past the last reward); up r − 1 (wrapping to 3); down r + 1, back to 0 past row 3 or when the rows run out (rows < first row + r); with no direction, L1 (`+0xDC`, tested first) pages back by 4 rows (`+0x58`; from the start to the last page, ⌊(rows − 1)/4⌋ × 4, a signed division), else R1 (`+0xCC`) forward (back to 0 at the end; ported 2026-10-11). The index (first row + r) × 8 + c is held to the last reward. When the focus or page changed: the page refills, the help line updates, sound 2 for up and down, 1 otherwise; when nothing changed, sound 4.

**Accept** on the focused reward: owned → sound 6 and view it (`fe_gallery_view`, `0x1D0440`), except cheat characters (sound 4); not owned → refused (sound 4) unless opened from a lodge, the reward's peak is this peak and its cost is within the character's money, then sound 6 and the buy popup (`fe_gallery_open_buy`, `0x1D0558`, the reward's name, cost and the money). When the buy popup closes with yes (`fe_gallery_child_news`, `0x1CFD60`), `fe_gallery_buy` (`0x1D0368`): the back end's `0x157F90(slot, character, kind, index, pay)` buys it, the money is read again and the texts refresh. While any other child is open the gallery isn't drawn. **Back**: sound 3, the cells hidden, `TransitionOut`, and the factory's back state (told whether it came from a lodge).

**Ported 2026-10-11** (`ssx3_hud::gallery`, read again for it): the flow's case for the rewards room (`fe_flow_next`, the jump table at `0x460D90`) makes the kind's gallery with the caller's slot and gp−0x1718 (in the lodge) as the lodge flag; back goes to the rewards room. The objects (`fe_gallery_object`, `0x1CF868`): `helptext` (`+0x900`) and `orange select bar` (`+0x8F8`) hidden; `arrow_up`, `arrow_down`; `max_rewards` (`+0x918`) and `num_rewards` (`+0x914`) `%d` of `+0x68` and `+0x6C` (both 0 then: the list is built after the screen); `slash` "/"; `Menu0000` (`+0x8F4`); `Poster icon` the kind's texture (`poster icon`, `trading card icon`, `art icon`, `video icon`, `toys icon`); `screentitle` and `reward name colon` the kind's keys; `Page of text`, `reward name`, `reward cost` emptied; `you have amount` the money (`+0x15C`); `ic_R_C` (`0x441040`) their index as value, hidden; `bg_R_C` (`0x4410C0`) hidden. The cells' colour `0x4C6218` and the focused cell's `0x4C6208` are set by `fe2_static_init` (`0x1DC870`…: (0.6, 1, 1, 1) with gp−0x57D8, and white). The kinds' accessors: `+0x114` the record (`+0xA28` + index × 4), `+0x11C` the cost (`+0x0C` × 10 when positive), `+0x124` the peak (`+0x0E`), `+0x12C` the name (`+0x00`); `+0xD4` an owned reward's uploaded icon (−1 none; the cheat characters' base −1), then `+0xDC` a texture (the cheat characters' face, `0x1D1AA8`; the base 0). **`+0x6C` is never written** after the constructor (the preview's own `+0x6C` is another object's): `fe_gallery_count_text` puts it (0) in `max_rewards` and the count in `num_rewards`. Buying (`fe_gallery_buy`): `reward_grant_kind` (`0x157F90`, kinds 3–7 their grant with pay 1: `reward_grant_poster` `0x158040` spends the record's cost × 10 when positive; kind 8 `reward_unlock_character(index + 10)`), the money read again, then `+0x154` (texts), `+0x10C` (help), `+0x15C` (money), `+0x16C` (the select bar, which puts the icon on the focused cell). The port takes the rewards file and the icon file as in at once (no polling), asks for each owned reward's icon by name from the kind's icon file (`ICON_TEXTURE` + n), and has no shoulder buttons: paging (`+0xCC`, `+0xDC`) can't be done, so only the first 32 rewards are reached; viewing (the preview `fe_preview_new` `0x1D1AE8`, the movie player for videos) isn't ported.

**The help line** (`fe_gallery_help`, `0x1D0690`): owned: `kT_129HELPViewItem` (cheat characters `kT_129HELPSelectCheatChar`); a cheat character that can't be bought (its peak is negative): the record's own help text (`+0x08`); from the main menu: `kT_129HELPBuyInCTM`; on another peak: `kT_129HELPBuyInPeak1`–`3`; too dear: `kT_129HELPSaveCashItem`; else `kT_129HELPBuyItem`.

**Viewing**: posters, cards, art and toys open the preview; videos the movie player.

### The preview (`130rewardposter`, `cFEStatePreviewReward`)

0x78 bytes, `fe_preview_new` (`0x1D1AE8`, vtable `0x469638`), a child of the gallery. `fe_preview_set_item` (`0x1D2120`) loads the record's picture (its `+0x04`, `0x1D2198` through the front end's loader); when it is in (`fe_preview_poll_picture`, `0x1D21E0`) the frame is chosen by its shape: wider than tall `Horizontal`, taller `Vertical`, else `Square` (shape and bitmap elements, `fe_preview_object` `0x1D1CE0`), and the title is the kind's (`kT_OVRCMNPosters`, …). Back (`fe_preview_input`, `0x1D2038`): sound 3, `TransitionOut`, closed. Read again and ported 2026-10-11 (`ssx3_hud::gallery::Preview`): `fe_gallery_view` (`0x1D0440`) opens it for kinds 3, 4, 5, 7 (0x78 bytes, id 0x30, vtable `0x469638`) and the movie player for 6 (`fe_movie_new`, `fe_movie_set_file` with the record's `+0x04`); its setup (`fe_preview_setup`, `0x1D1C50`) loads `130rewardposter` with its thread 0 and sets `Menu`'s `+0x90` bit 3; the picture is asked of the outfit cache (`fe_preview_ask_picture`, `0x1D2198`: `0x19DA48(cache, the slot's character, file, 9, 1, 0)`) and polled each update before the input (`fe_preview_update`, `0x1D1FF8`); `Poster icon` takes `poster icon`, `trading card icon`, `art icon` or `toys icon`; `reward name` the name raw (posters, art, toys) or hidden (cards); the shapes and bitmaps (`Square`, `Horizontal`, `Vertical` `shape`/`bitmap`) are kept and hidden, the chosen shape's bitmap given the picture (`+0x78` the texture, `+0x7C` 0) and the shape shown; Triangle also hides the bitmaps; its answers (`0x1D1FC0`): back, 8, 9 the thread, else both.

### The movie player (`MoviePlayer`, `cFEStateVideoPlayer`)

0x280 bytes, id 6, `fe_movie_new` (`0x1D2338`, vtable `0x469568`): `fe_movie_set_file` (`0x1D25E0`) takes the video record's file (`data/movies/intro.mpc`, `mtnalive.mpc`). Setup makes the player object (0x44 bytes, `0x252D90`) and `fe_movie_play` (`0x1D2630`): the music paused (the audio system's `+0x118`, `0x2B3798`), the movie opened (`0x252E70`) and started (`0x253338`). Each tick the movie steps (`0x253410`); it ends (`fe_movie_finish`, `0x1D2680`: music resumed, closed) when it runs out or a skip was asked: X or Triangle, when skippable (`+0x270`; `fe_movie_input` `0x1D2560`). The draw shows the frame (`0x253368`) under the state's screen.

## The trophy rooms

**The mountain room** (`125mountainroom`, title `kT_TITLETrophyRoom`; `fe_mountainroom_new` `0x1D26C0`, id 0x2B, vtable `0x469498`): the character, the highest peak open (`+0xB4`: the last peak for which `0x145F90` says 0), the character's average level (`stats_average_level`, `+0xB8`) and its peak pass (`0x156B98`, its picture loaded by `fe_mountainroom_load_pass` `0x1D31A8`). Shown: the level as a digit texture (`nm<level>w`) on `level numb back`/`front`; **a marker for every event on the race and freestyle paths of each peak** (`fe_mountainroom_markers`, `0x1D3388`, from the path table `0x45A6F8`: 40 bytes a peak, 10 a path, (type, event) pairs ended by a negative type, up to five): by type, 0 `mrk_race_n`, 1 `mrk_slopestyle_n`, 2 `mrk_superpipe_n`, 3 `mrk_bigair_n`, 4 `mrk_racebackcountry_n`, 5 `mrk_freestylebackcountry_n` (types 6 and up have none), in `dot_visit arrow` when the character holds a medal in it and `dot_loc arrow` when not. The menu (`fe_mountainroom_event`, `0x1D2FB0`): item 0 (`Peak pass text`) shows the pass (`fe_mountainroom_show_pass`, `0x1D3328`); items 1–3 (`peak1`–`peak3`) go to the factory with peak 0–2. Focus help: `kT_HELPViewPass`; `kT_HELPViewTrophies`; peaks 2 and 3 say `kT_MAPHELPLockedPeak2`/`3` until open (help only: selecting is not refused here).

**The peak room** (`126peakroom`; `fe_peakroom_new` `0x1D37C8`, vtable `0x4693C8`; `+0xE0` the peak, title `kT_Peak1name`–`3name`): four trophies, one per path (race, freestyle, explore, earnings), each shown with its trophy record's icon (`0x156B00(peak, path)`) once the path is done (`reward_path_done`) and hidden before; the path items carry the path as their value. For the focused path, up to five goal rows (`fe_peakroom_show_goals`, `0x1D3FC8`; elements `mdl_backN`, `mdl_N`, `txtmdl_N`, `Ntext_blocks`, `Ncheck`, `Nnocheck`): the goal's name, `Ncheck` and the medal's icon (`0x156B50(path, medal)`) when one is held, `Nnocheck` when not.

**The trophy room** (`127trophyroom`; `fe_trophyroom_new` `0x1D42B0`, vtable `0x4692F8`; `+0x54` peak, `+0x58` path): title `kT_TITLERaceTrophy`, `kT_TITLEFSTrophy`, `kT_TITLEExploreTrophy`, `kT_TITLEEarningsTrophy` by path; row 0 the trophy's name, rows 1… the goals' names, rows past the goal count hidden; `bitmap` the trophy (`0x1D47E8`).

**The career goals** (shared by the rooms): `fe_goal_count` (`0x1CE738(peak, path)`): the events listed for the path (up to five). `fe_goal_medal` (`0x1CEDD8`): for the explore path, goal 0 the collectible tier and goal 1 the big challenge tier; for the earnings path the earnings tier; else the medal in the listed event (`reward_medal`). `fe_goal_name` (`0x1CE7A0`): explore `kT_OVRCMNCollectibles`/`kT_TITLEBigChallenges`, earnings `kT_OVRCMNEarnings`; by event type, 4 the peak's back-country race (`Happiness`/`Ruthless`/`Throne` + `kT_cmnRaceCaps`), 5 its jam (`Happiness Jam`, `Ruthless Jam`, `Throne Jam`), 6–11 `kT_EventPk1Race`, `kT_EventPk2Race`, `kT_EventAllPeakRace`, `kT_EventPk1Jam`, `kT_EventPk2Jam`, `kT_EventAllPeakJam`, others the event's name (`0x144C60`). `fe_goal_detail` (`0x1CEA28`): earnings "you earned" with the money earned; explore "%d of %d" collectibles or big challenges; race the best time as minutes and seconds (`%02.0f:%02.0f`); freestyle the best score.

**The rewards room** (`128rewardsroom`; `fe_rewardsroom_new` `0x1D4C10`, vtable `0x469228`): six items, each carrying a kind (`poster` 3, `trading cards` 4, `art` 5, `video` 6, `toys` 7, `cheat character` 8), and the counts `txtmdl_0`–`5` as "owned / total" (`fe_rewardsroom_count_text`, `0x1D4FD8`: `0x157588(slot, character, kind)` of `0x157280(kind)`). Select asks the factory for that kind's gallery; back for the previous state (`fe_rewardsroom_event`, `0x1D4EF0`).

**Read again 2026-10-11 and ported** (`ssx3_hud::rooms`, the front end's states 43–46; [frontend.md](frontend.md) *The flow* for where they lead). The states' ids: the mountain room 0x2B (43), the peak room 0x2C (44), the trophy room 0x2D (45), the rewards room 0x2E (46); the factory is the flow (`fe_flow_next`, `fe_flow_back`).
- **The rewards room**: setup `0x1D4CA8` (`128rewardsroom` with its thread 0, the music's screen 6); start and end the menu memory's; `+0x4C` always 1 (both callers pass it); objects `art` 5, `video` 6, `poster` 3, `toys` 7, `trading cards` 4, `cheat character` 8, the counts `txtmdl_0`–`5` for kinds 5, 3, 7, 4, 8, 6. `reward_kind_total` (`0x157280`): kinds 3–7 the rewards file's counts, **8 the constant 20**; `reward_kind_owned` (`0x157588`): the owned bits counted (`bits_count`) over that total, kind 8 the 20 bits at the record's `+0xF57`. Chosen pushes the flow's next (no `TransitionOut`), back the flow's back. Its answers (`0x1D4FB0`, not a function in Ghidra): 8 and 9 the thread, else both.
- **The mountain room**: `fe_mountainroom_new` keeps the slot's character (`+0xB0`), the last peak `career_peak_locked` (`0x146008`) says open (`+0xB4`), the stats' average level (`+0xB8`), the pass record (`0x156B98`: the rewards file's type 2, character × 3 + peak; `+0xC0`), the textures `dot_loc arrow` (`+0xAC`) and `dot_visit arrow` (`+0xA8`), and asks for the pass's picture at once (`fe_mountainroom_load_pass`: the outfit cache, `0x19DA48(…, character, the record's file, 10, 1, 0)` into `+0xBC`). Setup `0x1D29D8`: `125mountainroom` with its thread 0, `Numb 1`–`Numb 3` written `1`–`3`, the music's screen 7. Objects: `screentitle` `kT_TITLETrophyRoom`; `Group peak pass` (`+0x48`), `Front` (`+0x4C`), the markers (`mrk_race_0`–`4`, `mrk_slopestyle_0`–`2`, `mrk_superpipe_0`–`2`, `mrk_racebackcountry_0`–`2`, `mrk_freestylebackcountry_0`–`2`, `mrk_bigair_0`–`2`) and `helptext` (`+0x54`) hidden; `peak pass` kept (`+0x50`); `level numb back` and `front` the texture `nm<level>w` (the string `nm1w` with its third byte the level's digit); `Peak pass text` 0, `peak1`–`peak3` 1–3. Start (`0x1D2AD8`): the markers, then the menu memory. **The markers** go through the race and freestyle paths of each peak in order and take the next free marker of the entry's type (0 race, 1 slope style, 2 super pipe, 3 big air, 4 back country race, 5 back country freestyle), shown, `dot_visit arrow` when `fe_goal_medal` is below 4 unsigned (a medal held; none is −1) else `dot_loc arrow`. **Before input** (`0x1D2EE8`, the state's `+0x44`): while `Group peak pass` is drawn it takes every button; Triangle (the input's `+0x34`) plays sound 3 and hides it. **The update** (`0x1D3168`): with the pass asked for, `0x1D3208` polls the cache; once in, it is uploaded (`pass`) into `peak pass`'s `+0x78` and `+0xC4`, the group shown again when it is up without `Front`, the request given back; then the input. Chosen (`fe_mountainroom_event`): value 0 `fe_mountainroom_show_pass` (the group, and `Front` once the picture is in); else the flow's next with the value less one (the peak). Back the flow's back. Focus: `helptext` shown with `kT_HELPViewPass` (0), `kT_HELPViewTrophies` (1; 2 and 3 when open), `kT_MAPHELPLockedPeak2`/`3`. Answers (`0x1D2F88`): 8 and 9 the thread, else both.
- **The peak room**: `fe_peakroom_new(…, slot, peak)`: the character `+0xDC`, the peak `+0xE0`. Setup `0x1D38D8` (`126peakroom`, thread 0); start `uistate_start` alone (no menu memory). Objects (`fe_peakroom_object`): `screentitle` by the peak; `check`, `nocheck` their textures kept (unused); `helptext` (`+0xD0`) hidden; `trph_race`, `trph_freestyle`, `trph_explore`, `trph_earn` (`0x4411F0`, `+0x48`…) the trophy record's icon (type 0, path × 3 + peak, its third string: `trc1`…) when the path is done, else hidden; `race`, `freestyle`, `explore`, `earnings` (`0x4411E0`) the path; the goal rows `mdl_back0`–`4`, `mdl_0`–`4`, `txtmdl_0`–`4`, `0text blocks`–`4text blocks`, `1check`–`5check`, `1nocheck`–`5nocheck` hidden with the row as their value. Focus: the help (`0x1D3F10`: `kT_HELPSelectGoal` on a path done, else `kT_HELP_LockedGoal`), then `fe_peakroom_show_goals`: every row hidden; per goal its name, box and back shown, then with a medal (`fe_goal_medal` ≠ −1) `mdl_N` the medal record's icon (type 1, path × 4 + medal: `racp`…) and the check, else the cross. Chosen on a path done: the flow's next with peak << 16 | path. Back: the trophies hidden, the flow's back. Answers (`0x1D3E50`): chosen, both on a path done, else 0x10 (the menu's refusal); 8 and 9 the thread; else both.
- **The trophy room**: `fe_trophyroom_new(…, slot, peak, path)`; `0x1D4960` asks the cache for the trophy's picture (its record's second string) and each of the path's four medals' (`+0x74`…, counted in `+0x5C`); `+0x9C` the row focused, −1. Setup `0x1D43B0` (`127trophyroom`); start `uistate_start`. Objects: `bitmap` (`+0x48`) drawn by the row focused; `stats` (`+0x4C`) hidden; `screentitle` `kT_TITLERaceTrophy`, `kT_TITLEFSTrophy`, `kT_TITLEExploreTrophy`, `kT_TITLEEarningsTrophy`; the rows `trophy`, `event_0`–`event_4` (`0x441200`) their index, those past the goal count hidden and passed over (`+0x44` with 1), the trophy's row the trophy record's name, the others `fe_goal_name`; `0text blocks`–`5text blocks` likewise hidden past the count. Focus (`0x1D46E0`): the row kept, the bitmap (`0x1D47E8`: row 0 the trophy's picture when the path is done; a goal its medal's when one is held; else hidden) and the details (`0x1D48D8`: `stats` hidden on row 0, else shown with `fe_goal_detail`). Back: `bitmap` hidden, the flow's back with the peak. The update (`0x1D47A8`): while pictures are out, `0x1D4A68` takes each one in (uploaded as `trph`), gives the request back and draws the bitmap again. Answers (`0x1D46A8`, not a function in Ghidra): chosen, 8 and 9 the thread (chosen without its sound); else both.
- **The goals** in full: `fe_goal_count(peak, path)` (the decompile drops the path); `fe_goal_medal` for the earnings path is `reward_earnings_tier` (`0x158B60`): 1 once the lifetime earnings reach the peak's goal (`0x45AC68`), else −1. `fe_goal_detail`: the earnings `kT_CMNYouEarnedNum` with the money (`fe_format_money` through `%S`); the explore path `kT_CMNColllectNum` with the collectibles found (`0x1536F8`: the count bytes of the peak's events) and in all, or `kT_CMNChalCompNum` with the big challenges; a race goal its best value (`0x1589D0`: the result record's `+0x04`, 0 without one) divided by 60 unsigned, quotient and remainder each as a float through `%02.0f:%02.0f` into `kT_OVRCMNYourBestTime`; a freestyle goal the best value into `kT_OVRCMNYourBestScore`.

## The memory card dialogs

One base state runs every load, save, delete and format with the memory card manager (`MCManager`, saves area; got from the game manager by `0x227FC8`): `fe_memcard_base_new` (`0x1D53F8`, vtable `0x46C5C0`, 12 callers); its derivatives are three front end states (`0x46B1B0`, `0x46BC10`, `0x46BE68`, first half) and the overlays' autosave, profile save and replay save (`0x471BC0`, `0x472568`, `0x471EF8`, `0x472080`). The derived classes fill the slots `+0xDC`–`+0x17C`.

**Binding** (`fe_memcard_bind`, `0x1D54D0`): the state becomes the manager's current client (gp−0x10C8) and fills the manager's 43 callbacks with its message handlers (below); the save's kind (`+0x1BC`) sets the manager up: 0 the career profile (its size from `0x152C18`, mode 1), 1 a replay (512 KB, mode 0), 2 the options (`0x1529B8`, mode 2). The save's file pattern `%s-%s*` (the product code and the save's base name) is kept at `+0x11C`; new saves are named `%s-%s%04d` (`0x1D59E8`).

**Messages** (each handler formats its string with the card slot's name, `0x241CA0`, sets the dialog's step `+0x19C` and shows it, `fe_memcard_show_dialog` `0x1D8578`, with its buttons):

| Step | Handler | Message | Buttons |
|---|---|---|---|
| 1 | `0x1D6930` | `kT_MEMOVOverWriteFile` | two |
| 2 | `0x1D6A28` | `kT_POPUP200CreateEdit` | two |
| 3 | `0x1D76D0` | `kT_MEMConfirmDeletePS2` | two |
| 5, 6 | `0x1D66F8`, `0x1D6810` | `kT_MEMOVSaveDone`, `kT_MEMOVLoadDone` | Continue |
| 7, 8 | `0x1D7F18`, `0x1D8068` | `kT_MEMDeleteSuccess`, `kT_MEMOVDeleteFailedError` | Continue |
| 9 | `fe_memcard_msg_not_detected` (`0x1D6DD0`) | `kT_MEMOVNotDetectedPS2` | Cancel, Retry (Retry highlighted); Continue alone while the manager is busy |
| 10, 11 | `0x1D6B18`, `0x1D6C70` | `kT_MEMOVLoadFailedPS2NGC`, `kT_MEMOVSaveFailed` | Continue |
| 12, 13 | `0x1D7058`, `0x1D71D8` | `kT_MEMOVGameCorruptPS2`, `kT_MEMCorruptSavePS2` | Continue; two |
| 14, 16, 17 | `0x1D7360`, `0x1D7468`, `0x1D7590` | `kT_MEMFormatCardPS2`, `kT_MEMOVFormatComplete`, `kT_MEMFEFormatFailed` | two; Continue |
| 18 | `0x1D7830` | `kT_MEMOVNotDetectedPS2` | Retry, Cancel |
| 19 | `0x1D79E0`, `0x1D7B60` | `kT_MEMFETooBigPS2` (not enough space) | Continue |
| 23, 24 | `0x1D7CB0`, `0x1D7DB8` | `kT_FENameAlreadyExists`, `kT_MEMDifferentMemcardPS2` | Continue |
| — | `0x1D8288`, `0x1D83F0` | `kT_MEMNoCardsPS2` (in the state's text box) | |

**Answers** (`fe_memcard_answer`, `0x1D8748`, from the dialog's news: button 0, 1, 2) set the result `+0x1C0` the update acts on: 2 **cancelled** (`fe_memcard_cancelled` `0x1D8C28`: every pending flag cleared), 3 **overwrite**, 5 create or edit (`0x1D86F8`), 6 **finished** (`0x1D86E8`), 1 an outcome left to the derived class (`+0xDC`). By step: overwrite (1) and corrupt save (13): the first button overwrites, the other cancels; create/edit (2): the first creates or edits, the other gives 1; confirm delete (3): the first deletes, the other cancels; saved, loaded (5, 6): finished; deleted (7) and formatted (16): their flags cleared, the work going on when more is queued (`+0x1DC`); delete failed (8) and name exists (23): cancelled; not detected (9: Cancel cancels, Retry retries; 18: the first retries, the other cancels); load or save failed (10, 11): cancelled; game corrupt (12): the first gives 1, the second retries, a third shows the corrupt-save message; format (14): the first formats, the second cancels; format failed (17), different card (24): cancelled; too big (19): the first cancels, another retries. After a cancel, a client marked to quit (`+0x204` = 1) is finished at once. Every dialog closes after its answer.

**The update** (`fe_memcard_update`, `0x1D8E28`): input (the overlays' update in a race, else the base); once, the manager starts (`0x241258`) and the file list opens (`+0x11C`, `0x1D94B8`: `file display`, `kT_MEMFECheckingCardPS2`); the manager ticks (`0x23D4F0`) unless finished; the result calls the derived class (0 `+0xFC`, 1 `+0xDC`, 2 `+0x104`, 3 `+0xE4`, 4 `+0xF4`, 5 `+0xEC`, 6 `+0x10C` once the manager is idle); while the manager is in one of its busy states (`0x0B`, `0x0F`–`0x12`, `0x19`, `0x1A`, `0x1F`–`0x22`, `0x28`, `0x2C`) with no dialog, the busy text (`+0x17C`); a pending manager message (`+0x210`) goes to the dialog; the file menu's highlights follow which files can be used (`+0x134`, `+0x13C`). Left and right (`0x1D8C98`, `left arr`/`right arr`) change the card slot.

**Loaded** (`fe_memcard_on_loaded`, `0x1D5F88`, the manager's callback 8): a profile goes to the back end (`0x152E50`); the options save (`save_global_load`) is applied to the audio from **the options word** (`0x535010`): bits 0–3 the music volume, 4–7 the speech volume, 8–11 the effects volume, 12–13 the output mode (`0x1D6508`), 16 arcade, 17 the DJ (with ui.md's language bits 22–24 and HUD bits 30–31).

**The confirm popup** (`cFEPopupConfirm`, `fe_confirmpopup_new` `0x1D9A10`, vtable `0x46C4D0`): the popup with the memory card's extra methods (`+0xCC`–`+0xE4`: set a button's label, highlight one, the message), the dialog the handlers above fill.

## Options screens

**Screen position** (`24screen_position`, vtable `0x46AE70`; built by the options screen, first half): the offsets start from the options block, x the signed byte at `0x535016`, y at `0x535015` (`fe_screenpos_setup`, `0x1DEE58`). Each tick (`fe_screenpos_update`, `0x1DF098`): left x − 1, right x + 1, up y + 1, down y − 1 (each plays its `hl …` thread); **x is held to ±20 and y to ±30**, sound 4 when pushed past; the offsets go to the graphics manager at once (`+0x64(x, y)`). X marks them kept (sound 6), Triangle marks them dropped (sound 3); either closes it. The opener reads x, y and kept through `+0xBC` (`0x1DF070`) and stores them.

**THX** (`156thx`, vtable `0x46AF40`): two pages. The first shows `kT_THXBrightness` (a brightness pattern); X shows the colour bars (`barsps2`, `kT_THXBars`); X again closes it (sound 6 each; `fe_thx_input` `0x1DECB0`).

**Read again 2026-10-11 and ported** (`ssx3_hud::frontend`, `Kind::ScreenPos`, `Kind::Thx`): the screen position is a child of the game options (item `6`), 0x54 bytes; its setup loads the screen with its thread 0 and makes its own id (`+0x0C`) the screen name's hash; its update (vtable `+0x64`) replaces the state's input: it finds a pad with a button (`+0x164`, `+0x144`, pads 0 and 1), then Cross (`+0x2C`) sound 6, kept (`+0x50` = 1), Triangle (`+0x34`) sound 3, dropped; either sets the state's bit 7 and closes it (`uistack_close_top`); else left (`+0x9C`) x − 1 with `hl left`, right x + 1 `hl right`, up (`+0x8C`) y + 1 `hl up`, down y − 1 `hl down` (one per tick, in that order); out of ±20 or ±30 sound 4; both clamped; the graphics manager's `+0x64(x, y)` every tick. Its transition out (`0x1DF3C0`) answers done at once; its `+0xBC(n)` (`0x1DF070`): 0 x, 1 y, else kept. **The game options' news** (`fe_optgame_child_news`, `0x189648`, on 0x16): from the screen position (by its id) kept: bytes 6 and 5 of the options block the x and y, gp−0x1C20 set; dropped: the block's own offsets given the graphics manager again; from the reset question (`111resetopts`) Yes: `options_defaults_game`, gp−0x1C20, the boxes again (`fe_optgame_refill`), the speech's language; from id 0x1B (the video calibration) its `+0xBC(2)` (the base's, which answers 0: nothing); the Option interface committed after each. The video calibration (`0x1DEBD8` setup: `156thx`, its thread 0, `brightps2` (gp−0x1BB0) shown, `Text0000` `kT_THXBrightness`, `+0x48` 0; transition in and out `0x1DEBC8`, `0x1DEBD0` done at once): its input (`fe_thx_input`) takes every button; Cross the first time hides `brightps2`, shows `barsps2` (gp−0x1BAC), sets `Text0000` to `kT_THXBars` and hides `Text0001`; the second time sets its phase to 7 and bit 7; sound 6 either way. The port keeps the screen position in the options block (saved with the settings) but doesn't move the picture ([deviations](../deviations.md)).

**Reset options** (`111resetopts`, vtable `0x46B010`): Yes sets `+0x48`, No clears it, both close (`fe_resetopts_event`, `0x1DEAF0`); the opener resets.

## Online play (skimmed)

EA's servers are gone; what follows is the flow and what it changes locally. Every online state has a help popup (`help_popup`, `cFEStateNetHelpPopup`, `fe_helppopup_new` `0x1D9D90`, vtable `0x46A258`: a title, a message and up to six lines, each a string key with a button icon: `xselect`, `ps2triangle`, `ps2circle`, `updownarrows`, `leftrightarrows`; `0x1DA558` a line, `0x1DA570` the count, `0x1DA578` the texts), built by its `+0xCC` from `kT_HELP…` keys.

| Screen | Vtable | What it does |
|---|---|---|
| `201login_type` | `0x467FC8` | Use the account on the memory card, use another existing account, delete one, create a new one; network configuration (`cFEStateNetConfig`); disconnect; then login (`cFEStateLogin`) |
| create step 1 (setup `0x1B89A8`, first half) | `0x468300` | Account name, password and its confirmation, e-mail, two yes/no list boxes (inform, share information); checks for missing, too long and invalid entries; offers to save the account to the memory card (`kT_POPUP204SaveAccount` → `cFEStateNetAccountMem`) |
| `211create_step2` | `0x4681F0` | Birth date (month, day, year), gender, the legal agreement; under 13 refused (`kT_POPUP211UnderAge`), 13–17 needs a parent's e-mail; submits |
| `212create_duplicate` | `0x4680E0` | The name is taken: suggested names (`SelectName%d`) or a new one; persona name length |
| `259Online_Agreement` | `0x46A878` | The terms (`kT_TOS%03d`) in a scrolling text with a slider |
| `230online_main_menu` | `0x46A988` | Quick Matchup, Lobby, Stats, SSX World, Setup Character (`cFEStateOnlineCharacterSelect`), Log Off (OK/Cancel popup); back warns before leaving |
| `233QuickPlayPopup` | `0x46A768` | Pick the event types (race, big air, superpipe, slopestyle), search, abort, time out |
| `231lobby_menu` | `0x46A438` | Rooms by level (beginner, voice, advanced, expert), their players, voice channel; enter a room (password, full, invalid) → `cFEStateChatRoom`; create one |
| `232CreateRoomPopup` | `0x46A328` | Room name, password, level |
| `234SSXWorld` | `0x46A658` | Server news, quick messages, the agreement, options |
| `252News` | `0x467DA8` | The server's news in a scrolling text |
| `206QuickMessages` | `0x46A548` | The ten chat quick messages (`message%02d`, `Q%d: `): edit, save, reset to the defaults |
| `249Stats` | `0x467EB8` | Leaderboards: an event list (overall, race, freestyle), a course list, ranks with persona, result and points; times as `%02d:%02d:%02d.%02d` |
| `248lobby_reconnect` | `0x467C90` | Reconnecting (derived from the login screen) |

**Local effects**: an account saved to the memory card (step 1's popup), the quick messages (kept with the options, used by the keyboard's F-keys), the online options. Nothing else outside the session.

`0x1DA588`–`0x1DB760` are English-only debug menus for online play (`Create Account`, `Login Name:`, `Create Persona`, `Select Room`, `Room Occupants`, `Chat Menu`, `You've been Challenged!`, `Receiving Room List...`), built with the debug menu kit of the tools area (`0x2CA780`, `0x2CB9F0`); `0x1DBB00`–`0x1DD5C8` are that kit's item classes used here (methods in the vtables `0x46CF4C`–`0x46D5DC`; `0x1DCEE8` destroys a menu of them, called from `0x17D420`).

## The rest

- `0x1DBCE0` (`fe2_static_init`): this module's static constructor and destructor (called with 1 and 0 by `0x1E12F8`, `0x1E1318`): the module's global objects at `0x4C5D28`….
- `0x1DB7C0`, `0x1DB960`, `0x1DE7F8`: `std::vector` of pointers, insertion and growth, allocations tagged `StlBlock`.
- `0x1DD5E0`–`0x1E0000`: the compiler's out-of-line copies of the front end's states' constructors (uncalled: each calls `uistate_new` and stores a vtable) and their destructors (each stores its vtable and calls the base destroy `0x39DEE0`), the first half's states included; the FE base's default methods (`0x1DE8A8`, `0x1DE8B0`, `0x1DE8B8`, `0x1DE8F0`, `0x1DE950`, `0x1DE958`); the gallery kinds' small methods (`0x1DFAD0`–`0x1DFFF0`: the base's defaults, each kind's record at an index, cost = the record's `+0x0C` × 10 when above 0, peak = byte `+0x0E`, name = `+0x00`).

## Corrections to other docs

- [backend.md](backend.md): `0x157F90` buys a reward of any kind (`slot, character, kind, index, pay`), as the gallery uses it, not only a character.
- [ui.md](ui.md): the UI sound ids are 1 move, 2 move up or down, 3 back, 4 refused, 5 help, 6 accepted (ui.md names 4 and 6 only).

## Open questions

- The gallery's `num_rewards` and `max_rewards` show `+0x68` and `+0x6C`, and nothing in the gallery sets `+0x6C` but the constructor (to 0): one of the two counts may read 0 in the game. Check on PCSX2.
- `0x146D98`'s place ids `0x11`–`0x15` (read as the lodges) and the factory's ids for the rooms and galleries are decided in the first half.
- The memory card base's flag fields (`+0x1A8`, `+0x1B0`, `+0x1DC`–`+0x1F4`, `+0x204`) are only partly followed; the derived classes (first half, overlays) say what each result does.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1CEEE8` | `fe_gallery_new` | read | The gallery base: slot, character, money, the buying peak. |
| `0x1CF0F8`, `0x1CF1B0`, `0x1CF280` | `fe_gallery_setup`, `fe_gallery_start`, `fe_gallery_update` | read | Screen, rewards and icons; the bar's spacing; polls then input. |
| `0x1CF2B8` | `fe_gallery_input` | read | Moving, paging, accept, back. |
| `0x1CF868` | `fe_gallery_object` | read | The screen's elements, the cells, the title and labels by kind. |
| `0x1CFD60` | `fe_gallery_child_news` | read | Not drawn under a child; buys after a yes. |
| `0x1CFE18`, `0x1CFEA8`, `0x1CFF58`, `0x1D0040`, `0x1D0108` | `fe_gallery_icon_by_name`, `fe_gallery_load_icons`, `fe_gallery_poll_icons`, `fe_gallery_upload_icons`, `fe_gallery_free_icons` | read | The icon file. |
| `0x1D01C8`, `0x1D0280` | `fe_gallery_check_rewards`, `fe_gallery_poll_rewards` | read | The rewards file; the list built. |
| `0x1D0368`, `0x1D0440`, `0x1D0558`, `0x1D0638` | `fe_gallery_buy`, `fe_gallery_view`, `fe_gallery_open_buy`, `fe_gallery_owned` | read | Above. |
| `0x1D0690` | `fe_gallery_help` | read | The help line's rules. |
| `0x1D08D8`, `0x1D0B48` | `fe_gallery_fill_row`, `fe_gallery_fill_page` | read | Cells: icon, `dollar sign`, `questmark`. |
| `0x1D0C10`, `0x1D0D78`, `0x1D0EC0`, `0x1D0F00` | `fe_gallery_page_text`, `fe_gallery_item_text`, `fe_gallery_money_text`, `fe_gallery_count_text` | read | The texts. |
| `0x1D0F78`, `0x1D10F0` | `fe_gallery_place_cursor`, `fe_gallery_arrows` | read | The select bar; the arrows. |
| `0x1D1170`, `0x1D1310`, `0x1D14A8`, `0x1D1640`, `0x1D17D8`, `0x1D1970` | `fe_gallery_posters_new`, `fe_gallery_cards_new`, `fe_gallery_art_new`, `fe_gallery_videos_new`, `fe_gallery_toys_new`, `fe_gallery_cheatchars_new` | read | The kinds (table above). |
| `0x1D1240`, `0x1D19D8`, `0x1D11F0`, `0x1D1AA8` | `fe_gallery_posters_list`, `fe_gallery_cheatchars_list`, `fe_gallery_posters_icon`, `fe_gallery_cheatchars_icon` | read | A kind's list and owned icon (the other kinds alike). |
| `0x1D11E0`–`0x1D19D8` (other kinds) | — | skim | Each kind's icon file path, list, icon, list reset (`0x1D12D8` is not a Ghidra function). |
| `0x1D1AE8`, `0x1D1CE0`, `0x1D2038`, `0x1D2120`, `0x1D21E0` | `fe_preview_new`, `fe_preview_object`, `fe_preview_input`, `fe_preview_set_item`, `fe_preview_poll_picture` | read | The preview. |
| `0x1D2338`, `0x1D24F0`, `0x1D2560`, `0x1D25E0`, `0x1D2630`, `0x1D2680` | `fe_movie_new`, `fe_movie_update`, `fe_movie_input`, `fe_movie_set_file`, `fe_movie_play`, `fe_movie_finish` | read | The movie player. |
| `0x1D26C0`, `0x1D2B18`, `0x1D2FB0`, `0x1D3388` | `fe_mountainroom_new`, `fe_mountainroom_object`, `fe_mountainroom_event`, `fe_mountainroom_markers` | read | The mountain room. |
| `0x1D31A8`, `0x1D3328` | `fe_mountainroom_load_pass`, `fe_mountainroom_show_pass` | read | The pass picture; shown. |
| `0x1D37C8`, `0x1D3940`, `0x1D3FC8` | `fe_peakroom_new`, `fe_peakroom_object`, `fe_peakroom_show_goals` | read | The peak room. |
| `0x1D3CC8` | `fe_peakroom_event` | skim | Its element events (focus shows a path's goals). |
| `0x1D42B0`, `0x1D4438` | `fe_trophyroom_new`, `fe_trophyroom_object` | read | The trophy room. |
| `0x1D4C10`, `0x1D4D20`, `0x1D4EF0`, `0x1D4FD8` | `fe_rewardsroom_new`, `fe_rewardsroom_object`, `fe_rewardsroom_event`, `fe_rewardsroom_count_text` | read | The rewards room. |
| `0x1CE738`, `0x1CE7A0`, `0x1CEA28`, `0x1CEDD8` | `fe_goal_count`, `fe_goal_name`, `fe_goal_detail`, `fe_goal_medal` | read | The career goals' texts. |
| `0x1C5930`, `0x1C5808` | `fe_popup_new`, `popupdesc_set_button_key` | read | The popup and its description. |
| `0x1C5C78`, `0x1C6B50` | `fe_popup_trans_in`, `fe_popup_layout` | read | The opening; the description applied. |
| `0x1C8130`, `0x1CA6E8` | `fe_text_to_string`, `fe_text_fit_entry` | read | Text values; fitting a typed text. |
| `0x1C9BE0`, `0x1CA2E0` | `fe_popup_open_confirm`, `fe_popup_event` | read | The nested Yes/No; the popup's events. |
| `0x1CABF0`, `0x1CACE0`, `0x1CAA60` | `fe_buypopup_new`, `fe_buypopup_object`, `buydesc_set_reward` | read | The buy popup. |
| `0x1CB078`, `0x1CD390`, `0x1CDBE0` | `fe_keyboard_new`, `fe_keyboard_trans_in`, `fe_keyboard_input` | read | The keyboard: fields, layouts, input. |
| `0x1CC228`, `0x1CC668`, `0x1CC730`, `0x1CE628` | `fe_keyboard_press`, `fe_keyboard_insert_char`, `fe_keyboard_find_char`, `fe_keyboard_quick_message` | read | Keys. |
| `0x1CE410`, `0x1CE5A8` | `fe_keyboard_set_key_enabled`, `fe_keyboard_key_enabled` | read | The two layers' enabled keys. |
| `0x1D53F8`, `0x1D54D0` | `fe_memcard_base_new`, `fe_memcard_bind` | read | The memory card base; the manager's callbacks. |
| `0x1D5F88` | `fe_memcard_on_loaded` | read | A profile or the options applied. |
| `0x1D6DD0` | `fe_memcard_msg_not_detected` | read | One message handler, the model of the rest. |
| `0x1D8578` | `fe_memcard_show_dialog` | skim | Shows the dialog (`cFEPopupConfirm`). |
| `0x1D8748`, `0x1D8C28` | `fe_memcard_answer`, `fe_memcard_cancelled` | read, partly read | The answers by step (flags not all followed); cancelled. |
| `0x1D8E28` | `fe_memcard_update` | partly read | Above; the derived slots not followed. |
| `0x1D9A10`, `0x1D9D90` | `fe_confirmpopup_new`, `fe_helppopup_new` | skim | The memory card's popup; the help popup. |
| `0x1DEE58`, `0x1DF098` | `fe_screenpos_setup`, `fe_screenpos_update` | read | Screen position. |
| `0x1DECB0`, `0x1DEAF0` | `fe_thx_input`, `fe_resetopts_event` | read | THX; reset options. |
| `0x1BFEB8` | `net_mainmenu_event` | read | The online main menu's choices. |
| `0x1C4580` | `net_stats_show_lists` | skim | Shows or hides the stats' event and course boxes. |
| `0x1DB7C0` | `stl_vector_insert_ptr` | read | `std::vector<T*>` insertion (`StlBlock`). |
| `0x1DBCE0` | `fe2_static_init` | skim | The module's static constructor and destructor. |
| `0x1B8C80`–`0x1BA428` (26) | — | skim | Create step 1 (vtable `0x468300`): its events, help, popups, the entry checks, the field setters (`EnterAccountName` …). |
| `0x1BA470`–`0x1BBD50` (30) | — | skim | Create step 2 (`211create_step2`): birth date, gender, legal, age rules, submitting, congratulations. |
| `0x1BBDA8`–`0x1BC9D8` (13) | — | skim | Duplicate name (`212create_duplicate`), persona submit, account save. |
| `0x1BCBA0`–`0x1BE820` (30) | — | skim | The lobby (`231lobby_menu`, constructor `0x1BCBA0`): rooms, players, entering, passwords, the room list. |
| `0x1BE870`–`0x1BEDA0` (8) | — | skim | Create room popup (`232CreateRoomPopup`). |
| `0x1BEE78`–`0x1BFC00` (13) | — | skim | Login type (`201login_type`), network configuration, disconnect. |
| `0x1BFC40`–`0x1C04A8` (13) | — | read, skim | The online main menu (`230online_main_menu`). |
| `0x1C04F0`–`0x1C0EF0` (10) | — | skim | The online agreement (`259Online_Agreement`). |
| `0x1C0F88`–`0x1C1BD0` (13) | — | skim | Quick matchup (`233QuickPlayPopup`, constructor `0x1C0F88`). |
| `0x1C1C98`–`0x1C1EF0` (6) | — | skim | SSX World (`234SSXWorld`, constructor `0x1C1C98`). |
| `0x1C2140`–`0x1C2C98` (14) | — | skim | Quick messages (`206QuickMessages`). |
| `0x1C2D60`–`0x1C5060` (23) | — | read, skim | Stats (`249Stats`, constructor `0x1C2D60`): event and course lists, results rows, times. |
| `0x1C50A0`–`0x1C5588` (10) | — | skim | Server news (`252News`). |
| `0x1C5640`–`0x1C5AD8` (13) | — | read, skim | The popup description's setters, the popup's constructor and destructor (`0x1C5AD8`). |
| `0x1C5B40`–`0x1C5EA0` (7) | — | read, skim | The popup's setup, exit, start, transition in. |
| `0x1C5F68`–`0x1C9BB0` (38) | — | read, skim | The popup's layout: box pieces, glyphs, text sizing and wrapping (`getTextBoxSize`, `getMessageLineWrapSize`, `UITEXTTEMP`), `ScreenPopuponWidgetEvent` (`0x1C82A0`). |
| `0x1C9BE0`–`0x1CA8E8` (14) | — | read, skim | Confirmation, the popup's events, update, draw, messages, text fitting. |
| `0x1CA948`–`0x1CB008` (11) | — | read, skim | The buy popup and its description setters. |
| `0x1CB078`–`0x1CE628` (49) | — | read, skim | The keyboard: cursor moves, key names and labels, the text and cursor display (`EnterValue`, `CharacterCursor`, `StaticValue`, `0x1CCFB8` `cKeyboardPopup_setStatic`), the help popup. |
| `0x1CE738`–`0x1CEDD8` (4) | — | read | The career goals (rows above). |
| `0x1CEEE8`–`0x1D1AA8` (56) | — | read, skim | The gallery (rows above). |
| `0x1D1AE8`–`0x1D21E0` (10) | — | read, skim | The preview (`0x1D1BB0` its destructor, `0x1D2198` the picture's load). |
| `0x1D2338`–`0x1D2680` (10) | — | read, skim | The movie player (`0x1D23C8` its destructor, `0x1D2428` setup, `0x1D2478` exit, `0x1D24B0` draw). |
| `0x1D26C0`–`0x1D3388` (13) | — | read, skim | The mountain room (`0x1D2EE8` input, `0x1D3208` the pass's poll). |
| `0x1D37C8`–`0x1D3FC8` (8) | — | read, skim | The peak room (`0x1D3F10` `kT_HELPSelectGoal`). |
| `0x1D42B0`–`0x1D4B68` (12) | — | read, skim | The trophy room (`0x1D47E8` the trophy's picture; `0x1D48D8`–`0x1D4B68` helpers). |
| `0x1D4C10`–`0x1D5080` (7) | — | read | The rewards room. |
| `0x1D50C0`–`0x1D52C8` (5) | — | skim | Lobby reconnect (`248lobby_reconnect`). |
| `0x1D5378`–`0x1D6508` (13) | — | read, skim | The memory card base: constructors, destructor (`0x1D5470`), binding, names, loaded callbacks, the output mode (`0x1D6508`). |
| `0x1D66F8`–`0x1D83F0` (25) | — | read, skim | The memory card messages (table above). |
| `0x1D8578`–`0x1D9990` (26) | — | read, skim | The memory card state's methods: dialog, answers, file menu (`0x1D94B8`), slot arrows, update, read buffer. |
| `0x1D9A10`–`0x1D9D60` (5) | — | skim | The confirm popup. |
| `0x1D9D90`–`0x1DA578` (13) | — | skim | The help popup. |
| `0x1DA588`–`0x1DB760` (17) | — | skim | Online debug menus (English labels). |
| `0x1DB7C0`–`0x1DB960` (2) | — | read, skim | `std::vector` helpers. |
| `0x1DBB00`–`0x1DBCB0` (10) | — | skim | Debug menu item classes' methods. |
| `0x1DBCE0` (1) | — | skim | The static constructor (row above). |
| `0x1DC948`–`0x1DD5C8` (38) | — | skim | More debug menu item methods and destructors. |
| `0x1DD5E0`–`0x1DE9D8` (99) | — | skim | Out-of-line state constructors and destructors; the FE base's defaults; a `std::vector` growth (`0x1DE7F8`). |
| `0x1DEA10`–`0x1DEB98` (7) | — | read, skim | Reset options (and the destructor of vtable `0x46B0E0`). |
| `0x1DEBA0`–`0x1DECB0` (5) | — | read, skim | THX. |
| `0x1DEE30`–`0x1DF3C0` (5) | — | read | Screen position (`0x1DF070` its result query). |
| `0x1DF3C8`–`0x1DFA20` (29) | — | skim | Destructors of the front end's states (online screens, help popup). |
| `0x1DFA58`–`0x1DFFF0` (44) | — | read, skim | The gallery kinds' destructors and small methods. |
