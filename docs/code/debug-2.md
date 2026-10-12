# The debug menus, their framework and the debug front end, second pass

The functions of three areas that [network.md](network.md) and [frontend.md](frontend.md) left skimmed (round of 2026-10-12): 263 functions, read as PLAN.md §4 asks (disassembled or decompiled, gp words and tables resolved, callers found with `code-calls`/`code-refs`, vtables followed).
- **debug** (`0x24D058`–`0x251078`, 70): the menus' destructors, their vtable thunks and the two static constructors. The menus themselves and their values are in [network.md](network.md), *The debug menus*.
- **tools** (`0x2C82E8`–`0x2CFD30`, 142): two Huffman helpers, then the whole debug menu framework (`MenuSys`, the menu, every item kind).
- **debug-fe** (`0x1797C8`–`0x17FB40`, 51): the debug front end's `DebugMenu` and `LobbyMenu` and the small FEModule ([frontend.md](frontend.md), *The debug front end*).

**What retail reaches.** Almost nothing here runs in the shipped game:
- The debug area's static constructors run at boot (they build the seventeen menus and the Avalanche menu as globals and fill a unit's constant vectors); their destructors would run at exit, which never comes. No menu is ever pushed ([network.md](network.md)).
- The GameModule builds a `MenuSys` (`+0xA4`) and calls `menusys_input` and `menusys_is_open` each tick, but its stack stays empty: `menusys_input` returns at once and `menusys_is_open` is 0. Its only pushers are the debug front end and the submenu item. The replay's two calls (`0x230548`, which opens it to the replay, has no caller; `replay_menu_close` is reached from `replay_buttons` only with a nonzero argument, and the game passes 0, [replays.md](replays.md)) don't run either.
- The debug front end can't be entered: the retail title has one item ([frontend.md](frontend.md), the title). Two of its functions run anyway: the area's static initialiser `0x179808` (boot) and `lobbymenu_net_event` (`0x17D2D0`, from the lobby's tick `0x25A978` when online), which, with no lobby menu, only passes the event on (`0x258F58`).
- The Huffman helpers run when a replay is saved.

## The debug menus' destructors and statics (`0x24D058`–`0x251078`)

Each menu class (vtables `0x47F030`–`0x47F9C0`, one per menu, 0x58 bytes: `+0x0C` the deleting destructor, `+0x14` input `dbgmenu_input`, `+0x1C`/`+0x24` the action and change hooks, `+0x2C` draw, `+0x34`/`+0x3C` the push and pop hooks, `+0x44` the row box, `+0x4C` the item box) has a deleting destructor that destroys its items in reverse (`dbgitem_destroy` with 2; a colour item's submenu with `dbgmenu_delete`) and then the menu base (`dbgmenu_delete` with the caller's flags), and two 8-instruction thunks that forward the push and pop hooks to the base's (`dbgmenu_on_push`, `dbgmenu_on_pop`). The static constructor's teardown (`dbgmenu_static_init` with 0) calls ten of the destructors and destroys the others' items inline.

The Avalanche unit's static constructor (`dbgmenu_ai_static_init`, `0x250678`, with 1 and 0xFFFF) first fills the unit's copies of header constants: vectors and 4×4 matrices at `0x4D1308`–`0x4D1684` (ones, halves and zeros, the rest copied from `0x49DBA8`–`0x49DCB8`) and byte pairs `0x0101`…`0x0D0D` at gp−0x10…gp+0x60 (`0x4A4A60`–`0x4A4AD0`); nothing outside the function reads any of them. Then it builds the Avalanche menu (`dbgmenu_avalanche` at `0x4D1688`). With 0 it calls `dbgmenu_avalanche_delete` on it.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x24D058`, `0x24D078` | `dbgmenu_vfx_main_on_push`, `_on_pop` | read | The Visual Effects Main Menu's push and pop hooks (vtable `0x47F030`): forward to `dbgmenu_on_push` / `dbgmenu_on_pop`. Unreachable. |
| `0x24D098` | `dbg_print_stub_24d098` | read | A varargs function that only returns its first argument: a debug print compiled out. No reference. |
| `0x24D0D8` | `dbgmenu_render_toggles_delete` | read | Render Toggles (`0x4C92E0`, vtable `0x47F660`): 49 items, then the base. Called by the static teardown; never in retail. |
| `0x24D360` | `dbgmenu_vfx_test_delete` | read | Visual Effects Test (`0x4C9D28`): 19 items. |
| `0x24D480` | `dbgmenu_light_glow_delete` | read | Light Glow (`0x4CA1C0`): 31 items. |
| `0x24D630` | `dbgmenu_depth_fog_delete` | read | Depth Fog (`0x4CACC8`): 15 items and its colour item's submenu. |
| `0x24D738` | `dbgmenu_screen_tint_delete` | read | Screen Tint (`0x4CBB50`): 42 items. |
| `0x24D968` | `dbgmenu_board_trail_delete` | read | Board Trail (`0x4CCAA8`): 24 items. |
| `0x24DAC0` | `dbgmenu_powerup_fx_delete` | read | PowerUpFXToggles (`0x4CD240`): 17 items. |
| `0x24DBC8` | `dbgmenu_snowfall_delete` | read | Snowfall Toggles (`0x4CD688`): 24 items, two colour submenus. |
| `0x24DD50` | `dbgmenu_camera_splash_delete` | read | Camera Splash (`0x4CE6A8`): 78 items, four colour submenus. |
| `0x24E190` | `dbgmenu_path_arrow_delete` | read | PathArrow (`0x4D0E80`): 18 items. |
| `0x24F088` | `dbgmenu_vfx_main_delete` | read | Visual Effects Main Menu (vtable `0x47F030`): 19 items. Only through the vtable; the menu is a local of `dbgmenu_vfx_main`, never called. |
| `0x24F228` | `dbgmenu_plants_delete` | read | Plants (vtable `0x47F5B0`): 14 items. |
| `0x24F3C8` | `dbgmenu_height_fog_delete` | read | Height Fog (`0x47F4A8`): 5 items. |
| `0x24F480` | `dbgmenu_detail_delete` | read | Detail System (`0x47F450`): 12 items. |
| `0x24F588` | `dbgmenu_shell_delete` | read | Shell Renderer (`0x47F3F8`): 11 items (the menu is never built). |
| `0x24F6C8` | `dbgmenu_shadow_delete` | read | Shadow (`0x47F348`): 11 items. |
| `0x24F7C8` | `dbgmenu_snow_surface_delete` | read | Snow Surface (`0x47F2F0`): 9 items. |
| `0x24F8F0` | `dbgmenu_flags_delete` | read | Flags (`0x47F240`): 4 items. |
| `0x24FA58` | `dbgmenu_tube_delete` | read | Tube (`0x47F0E0`): 8 items. |
| `0x24F1A8`–`0x24F208` (4), `0x24F308`–`0x24F3A8` (6), `0x24F440`–`0x24F460` (2), `0x24F548`–`0x24F568` (2), `0x24F648`–`0x24F6A8` (4), `0x24F788`–`0x24F7A8` (2), `0x24F870`–`0x24F8D0` (4), `0x24F958`–`0x24FA38` (8), `0x24FAF0`–`0x24FB50` (4) | — | read | The other menu classes' push and pop thunks, alternating: forward to `dbgmenu_on_push` (`0x2CBC88`) and `dbgmenu_on_pop` (`0x2CBCF8`). |
| `0x24FB70`, `0x24FB90` | `dbgmenu_static_ctor_call`, `dbgmenu_static_dtor_call` | read | `dbgmenu_static_init(1, 0xFFFF)` from the constructors list (runs at boot) and `(0, 0xFFFF)` from the destructors list (never). |
| `0x250428`, `0x250448` | `dbgmenu_ai_vfx_main_on_push`, `_on_pop` | read | The AIVisual Effects Main Menu's hooks (vtable `0x47F968`). |
| `0x250468` | `dbg_print_stub_250468` | read | As `0x24D098`. |
| `0x2504A8` | `dbgmenu_avalanche_delete` | read | Avalanche (`0x4D1688`, vtable `0x47F9C0`): 34 items, then the base. From the static teardown and the vtable. |
| `0x250678` | `dbgmenu_ai_static_init` | read | Above: the unit's header constants (no reader), then `dbgmenu_avalanche(0x4D1688)`; with 0 its destructor. Runs at boot. |
| `0x250FB8`, `0x250FD8` | — | read | The Avalanche menu's push and pop thunks. |
| `0x250FF8` | `dbgmenu_ai_vfx_main_delete` | read | AIVisual Effects Main Menu: 3 items, then the base. |
| `0x251058`, `0x251078` | `dbgmenu_ai_static_ctor_call`, `_dtor_call` | read | `dbgmenu_ai_static_init(1, 0xFFFF)` / `(0, 0xFFFF)`. |

## The framework (`0x2C82E8`–`0x2CFD30`)

### Two Huffman helpers

The rest of the codex is read in [formats/huff.md](../formats/huff.md); `0x2C8420` (a leaf's depth), `0x2C8498` (the code lengths), `0x2C87A0` (a number), `0x2C8A20` (the numbers' class table) are covered there and keep their names. Checked again here: `0x2C8958` writes the clue's code, the number 0 and nine bits (a 0 and the byte), the escape for a literal equal to the clue; `0x2C89D0` writes a symbol: that escape when it is the clue, else its code.

### MenuSys

`MenuSys` (0x68 bytes): `+0x00` the depth, `+0x04` the stack (up to 17 menus), `+0x48` the command of this tick (11 = none), `+0x4C` the raw key (−1), `+0x50` the typed character (−1), `+0x54` enabled, `+0x58` the font, `+0x5C` the input map, `+0x60` the panel texture, `+0x64` the top margin. **Open** means not empty *and* enabled: `menusys_push` enables it, `menusys_pop` disables it when the stack empties (it has no empty check: a pop of an empty stack would read the depth word as a menu). Commands (`menusys_input`, [network.md](network.md)): 0 up, 1 down, 2 left, 3 right, 6 select, 7 Escape, 8 (from the pad's action 0x3D only), 9 Insert, 10 Delete. The input map's actions 0x3E–0x41 are four analogue values (left/right as 0x3F − 0x3E) and 0x42, 0x43 two modifiers (nonzero).

### The menu

A menu (0x130 bytes): `+0x00` the item count, `+0x04` the selected item, `+0x08` the first one shown, `+0x0C` the items (up to 70), `+0x124` its MenuSys while pushed, `+0x12C` the vtable (base `0x486840`). Moving (`dbgmenu_select_next`/`_prev`) wraps and skips items that aren't selectable (an item is selectable when visible, flag bit 0, and not disabled, bit 3); the old item gets "unfocus" (`+0x3C`), the new "focus" (`+0x34`, with 0 from below, 1 from above, 2 when set directly). The menu's input runs the selected item's: its 3 moves down, 4 up, anything else goes back to `menusys_input` (1 pop, 2 close all).

**The draw** (`dbgmenu_draw`): every visible item measured (`+0x24`); total height under 374 centres them vertically in 480 less the margin; over it, the first shown item scrolls so the selected one fits above 480 − margin − 106, starting at 53. Items are centred across 640 at the widest's width and drawn until one past the selected would cross 480 − margin − 53. An up arrow at (309, margin + 32) when scrolled, a down arrow at (309, 433) when items are left below, both 22 × 15. All in a 2D pass (`dbgmenu_begin_2d`: the render state pushed, blending set, a 640 × 480 orthographic view, the identity world matrix `0x4FEBA0`; `dbgmenu_end_2d` pops it).

**Each row** (`dbgitem_draw_row`): a nine-slice box (`dbgmenu_draw_box`: 5-pixel corners and edges from the MenuSys's texture, its quarters as UVs, the colour × 128, one priority step under the text), then up to three texts with a 2-pixel shadow: left at x + 16, centred, right at the right edge − 16, all at y + 5. Colours: the selected row's box `0x4D4D80` and text `0x4D4DA0`, others `0x4D4D90` and `0x4D4DB0` (set by the static constructor `0x2D26B0`, scripts area). A row's box (`dbgitem_measure_texts`, `0x2CA1F0`, read) fits its texts.

### The items

Every item starts with the base (`dbgitem_base_new`): `+0x00` its menu, `+0x04` flags (1: visible), `+0x08` an id, `+0x10` the vtable (0x50 bytes: `+0x0C` delete, `+0x14` input, `+0x1C` selectable, `+0x24` measure, `+0x2C` draw, `+0x34` focus, `+0x3C` unfocus, `+0x44` reset to default; `0x2D3720`, an empty method, for most). The base's input (`dbgitem_input`) maps the command to the menu's moves: up 4, down 3, 7 → 2 (close all), 8 → 1 (pop), else 0, and every kind's input calls it first, stops on its answer, and does nothing on a disabled item. An item changes its value, then calls its menu's change hook (`+0x24`; the base's does nothing).

| Kind (vtable) | Fields | Input | Shows |
|---|---|---|---|
| toggle (`0x4867F0`) | `+0x14` name, `+0x18` on text, `+0x1C` off text, `+0x20` the int | select, or left/right when both texts are given: bit 0 flipped | name left, on/off text right; with no texts the name centred |
| choice (`0x4867A0`) | `+0x14` name, `+0x18` count, `+0x1C` (text, value) pairs ending with a null text, `+0x20` the int | left/right: the previous/next value in the list (wrapping); a value not in the list goes to the first (left) or last (right); select: the menu's action hook | the entry whose value matches, else `-- Invalid --` |
| submenu (`0x486750`) | `+0x14` name, `+0x18` menu | select pushes the menu | name centred |
| back (`0x486700`) | `+0x14` name | select pops this menu | name centred (`Continue` in the front end) |
| action (`0x4866B0`) | `+0x14` name, `+0x18` right text, `+0x1C` argument | select: the menu's action hook (`+0x1C`) with the item and argument; its answer goes up | name (and text) |
| callback (`0x486660`) | `+0x14` name, `+0x18` function | select calls the function | name, `[Callback on Select]` |
| label (`0x486610`) | `+0x14` text | not selectable | centred |
| gap (`0x4865C0`) | `+0x14` pixels | not selectable | nothing, that tall |
| byte (`0x486570`) | `+0x14` name, `+0x18` a signed byte, `+0x1C`/`+0x1D` min/max (bytes), `+0x20` held, `+0x24` direction, `+0x28` carry | analogue (below) | `%d`; measured as `-99999999` |
| integer (`0x486520`) | `+0x18` the int, `+0x1C`/`+0x20` min/max, `+0x24`–`+0x2C` as above | analogue (below) | `%d` |
| float (`0x4864D0`) | `+0x18` the float, `+0x1C`/`+0x20` min/max, `+0x24` display scale (1), `+0x28` display offset | `dbgitem_float_input` ([network.md](network.md)) | value × scale + offset by `dbg_format_float`; measured as `-9999999999.999` |
| angle (`0x486480`) | `+0x18` a float in radians, `+0x1C`/`+0x20` min/max, `+0x24` held, `+0x28` direction | analogue: axis × max(1, held²/288) × 0.00005 × (max − min), clamped | degrees (× 57.29578) as `%3.2f` |
| text field (`0x486430`) | `+0x18` 16 bytes of text, `+0x28` the cursor | below | name left, text right; when selected a `_` at the end and a bar under the cursor |
| channel (`0x4863E0`) | `+0x14` the colour (4 floats), `+0x18` which, `+0x1C` held, `+0x20` direction | analogue: axis × max(1, ⌊held²/288⌋) / 2560, clamped 0–1 | `Alpha`, `Red`, `Green`, `Blue` by index; `%.3f  %03d` (value and value × 255.99); an 80 × 10 bar from the colour with this channel at 0 to it at 1, a marker at the value |
| group (`0x486328`, menu `0x486388` at `+0x18`) | `+0x14` the head item, `+0x18` an embedded menu, `+0x148` back to the item | the selected sub-item's input; moving past its first or last sub-item moves on in the outer menu | collapsed: the head item only; selected: every sub-item, indented 20 |
| colour (`0x486278`) | a group with four channels and a swatch | `0x2D00F8` (scripts area) | |
| swatch (`0x4862D8`) | `+0x14` the colour, `+0x18` name | not selectable | name and a 36-wide patch of the colour |

**Analogue input** (byte and integer): the axis is action 0x3F − 0x3E, dead below 0.1 either way; ticks held in one direction count up (reset on a change, and the carry then starts at ±1, so a tap moves one step); the step is axis × 0.1 × ⌊held²/288⌋ (signed divide), ÷ 20 with modifier 0x42, ÷ 5 with 0x43, ÷ 50 with both; it adds to the carry, the value becomes ⌊value + carry⌋ clamped to the range, and what wasn't used stays in the carry. **Reset** (`+0x44`): byte, integer and float go to the minimum when it is above 0, else to 0.

**The text field**: left/right move the cursor (wrapping over the text and one past it, at most 15); commands 4/5 step the character under the cursor down/up through letters, `_` and `!`; Insert (9) opens a `_` at the cursor (text up to 13); Delete (10) removes the character at the cursor; select answers 3 (on to the next item); a typed letter, `_` or `!` is inserted at the cursor (up to 13), Backspace (key 8) removes the one before it.

**Numbers as text** (`dbg_format_float`): d = ⌊log₁₀ value + 0.0000434⌋ picks `%.4f` (d < 0), `%.3f` (0), `%.2f` (1), `%.1f` (2), `%.0f` (3–6), `%.3g` (7 and more), into an EA string. The log of a negative value isn't guarded.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x2C82E8` | `huff_delta_encode` | read | (src, dst, n): each byte less the one before (0 before the first). From `huff_encode` for the delta kinds, which the replay's options never ask for. |
| `0x2C8698` | `huff_run_cost` | read | (context, n, k): the cheapest cost in bits of a run of n bytes with escape codes clue … clue + k: with k = 0, 0 for n = 0, 0x14 for n ≥ 0xFC, else the clue's length + 2 × the class of n + 3; with k > 0, the better of k − 1 and (n ÷ k codes of clue + k, the rest by k − 1) when that code is used. Called by `huff_build_codes` with k = min(n − 1, 8). |
| `0x2C8420`, `0x2C8498`, `0x2C87A0`, `0x2C8958`, `0x2C89D0`, `0x2C8A20` | (their names) | read | [formats/huff.md](../formats/huff.md); `0x2C8958` and `0x2C89D0` above. |
| `0x2C9FD8` | `dbgitem_input` | read | The base input: up → 4, down → 3, 7 → 2, 8 → 1, else 0. |
| `0x2CA048` | `dbgitem_selectable` | read | Visible (bit 0) and not disabled (bit 3). |
| `0x2CA090`, `0x2CA098` | `dbgitem_on_focus`, `dbgitem_on_unfocus` | read | Empty. |
| `0x2CA0A0`, `0x2CA0B0` | `dbgitem_visible`, `dbgitem_set_visible` | read | Flag bit 0. |
| `0x2CA0D8` | `dbgitem_disabled` | read | Flag bit 3; its range also holds the setter (`0x2CA0E8`). |
| `0x2CA110` | `dbgitem_command` | read | The MenuSys's command (`+0x48`) through the item's menu. |
| `0x2CA130`–`0x2CA1D0` (6) | `dbgitem_axis_3e` … `dbgitem_modifier_43` | read | Input actions 0x3E, 0x3F, 0x40, 0x41 (values) and 0x42, 0x43 (pressed) of the MenuSys's input map. |
| `0x2CA490` | `dbgitem_draw_row` | read | The row: the menu's box hook (`+0x44`), the font colour, a (2, 2) shadow, the three texts. |
| `0x2CA6B0` | `dbgitem_draw_texts` | read | The row in the selected or the normal colours. |
| `0x2CA7A8` | `dbgmenu_delete` | read | The base vtable back; freed on flag bit 0. 62 callers. |
| `0x2CA7D8` | `dbgmenu_fix_selection` | read | When the selected item isn't selectable, the next one. |
| `0x2CA830`, `0x2CA908` | `dbgmenu_select_next`, `dbgmenu_select_prev` | read | Above (focus with 0 or 1). |
| `0x2CA9E8` | `dbgmenu_input` | read | Above. |
| `0x2CAA70`, `0x2CAA78` | `dbgmenu_on_action`, `dbgmenu_on_change` | read | The base's hooks: 0, nothing. |
| `0x2CAA80` | `dbgmenu_draw` | read | Above. |
| `0x2CAEA8`, `0x2CB020` | `dbgmenu_begin_2d`, `dbgmenu_end_2d` | read | Above. |
| `0x2CB078` | `dbg_quad_fill` | read | Four vertices (UV, then x, y, 0, 1) of a screen rectangle and a UV rectangle, drawn as a strip (graphics device `+0x23C`). Also used by `0x2D0C20`. |
| `0x2CB1C0` | `dbgmenu_draw_box` | read | Above (the menu's `+0x44`). |
| `0x2CB5A8` | `dbgmenu_draw_item_box` | read | `+0x4C`: the box in the selected or normal colour. |
| `0x2CB5F0`, `0x2CB7F0` | `dbgmenu_draw_up_arrow`, `_down_arrow` | read | A selected box, then a 3-pixel chevron (6 untextured vertices) in the selected text colour, 6 in from the sides. |
| `0x2CBA78` | `dbgmenu_remove_item` | read | Removes item n, keeping the selection on the same item (or clamped, fixed when it was the one removed). |
| `0x2CBB38` | `dbgmenu_clear` | read | No items, selection 0. |
| `0x2CBB48` | `dbgmenu_sort` | read | `qsort` of the items with a comparator passed through gp+0x244C (wrapper `0x2D3D30`). |
| `0x2CBB90` | `dbgmenu_select` | read | Selects item n (negative from the end): unfocus, focus with 2. |
| `0x2CBC30`, `0x2CBC58` | `dbgmenu_selected_index`, `dbgmenu_selected_item` | read | After `dbgmenu_fix_selection`. |
| `0x2CBC88`, `0x2CBCF8` | `dbgmenu_on_push`, `dbgmenu_on_pop` | read | Keep the MenuSys at `+0x124`, clamp the selection, focus the selected item (2) / unfocus it, clear `+0x124`. |
| `0x2CBD40` | `menusys_new` | read | Depth 0, then `menusys_reset`. From the GameModule's load and `lobbymenu_new`. |
| `0x2CBD70` | `menusys_delete` | read | Frees on flag bit 0. |
| `0x2CBD98` | `menusys_reset` | read | Command 11, key and character −1, font, enabled, margin and depth 0. |
| `0x2CBDC0` | `menusys_is_open` | read | Depth > 0 and enabled. |
| `0x2CBDE0` | `menusys_set_enabled` | read | `+0x54`. |
| `0x2CBF70`, `0x2CBF78`, `0x2CBF80` | `menusys_command`, `menusys_key`, `menusys_char` | read | `+0x48`, `+0x4C`, `+0x50`. |
| `0x2CBF88`–`0x2CC040` (6) | `menusys_axis_3e` … `menusys_modifier_43` | read | `input_value` of actions 0x3E–0x41; 0x42 and 0x43 as nonzero. |
| `0x2CC078` | `menusys_draw` | read | The font's scale to 0.85 of its base, then the top menu's draw. |
| `0x2CC228`–`0x2CC480` (4) | `dbgitem_toggle_new`, `_input`, `_measure`, `_draw` | read | The toggle; the constructor takes (item, id, int, name, on, off). No caller in the executable. |
| `0x2CC4D8`, `0x2CC520`, `0x2CC560` | `dbgitem_choice_new0`, `_new_id`, `dbgitem_choice_new` | read | Empty, with an id, or (item, id, int, name, count, list); `0x2CC5D8` in the last's range sets a list and counts it. No callers. |
| `0x2CC618`, `0x2CC840`, `0x2CC960` | `dbgitem_choice_input`, `_measure`, `_draw` | read | Above (measured as the widest entry). |
| `0x2CCA48`, `0x2CCAB8`, `0x2CCAF0` | `dbgitem_submenu_input`, `_measure`, `_draw` | read | Select pushes `+0x18` on the MenuSys. |
| `0x2CCB60`, `0x2CCBD0`, `0x2CCC08` | `dbgitem_back_input`, `_measure`, `_draw` | read | Select pops. |
| `0x2CCC30`, `0x2CCC78` | `dbgitem_action_new0`, `_new_id` | read | Empty actions. |
| `0x2CCD30`, `0x2CCDB8`, `0x2CCE10` | `dbgitem_action_input`, `_measure`, `_draw` | read | Above. |
| `0x2CCE50`, `0x2CCE90` | `dbgitem_callback_new0`, `dbgitem_callback_new` | read | Empty, or (item, id, name, function); `0x2CCEE8` sets both. |
| `0x2CCEF8`, `0x2CCF68`, `0x2CCFA0` | `dbgitem_callback_input`, `_measure`, `_draw` | read | Above. |
| `0x2CD010`, `0x2CD018`, `0x2CD050` | `0x2CD010`; `dbgitem_label_measure`, `_draw` | read | Returns 0 (the label's `+0x1C`); the name centred. |
| `0x2CD0C0`, `0x2CD0C8`, `0x2CD118` | — | read | The gap: not selectable, a box 0 × pixels, draws nothing. |
| `0x2CD120`, `0x2CD178`, `0x2CD1C8` | `dbgitem_byte_new0`, `_new_id`, `dbgitem_byte_new` | read | (item, id, byte, min, max, name); `0x2CD250` in its range sets the range and clamps the value. |
| `0x2CD2A0`, `0x2CD2C8`, `0x2CD4E0`, `0x2CD518` | reset; `dbgitem_byte_input`, `_measure`, `_draw` | read | Above. |
| `0x2CD578`, `0x2CD5D0` | `dbgitem_int_new0`, `_new_id` | read | Empty integers; `0x2CD6A0` in `dbgitem_int_new`'s range sets the range and clamps. |
| `0x2CD6E0`, `0x2CD700`, `0x2CD918`, `0x2CD950` | reset; `dbgitem_int_input`, `_measure`, `_draw` | read | Above; the input is the byte's on a word. |
| `0x2CD9B0` | `dbgitem_float_new0` | read | An empty float, scale 1. |
| `0x2CDCA0`, `0x2CDCC8`, `0x2CDD00`, `0x2CDE28` | reset; `dbgitem_float_measure`, `dbg_format_float`, `dbgitem_float_draw` | read | Above. |
| `0x2CDE98`, `0x2CDF18`, `0x2CE090`, `0x2CE0C8` | `dbgitem_angle_new`, `_input`, `_measure`, `_draw` | read | Above; the constructor takes (item, id, float, name) and min/max in `$f12`/`$f13`. |
| `0x2CE1B0`, `0x2CE548`, `0x2CE638` | `dbgitem_string_input`, `_measure`, `_draw` | read | Above. |
| `0x2CEAA0`, `0x2CEC10`, `0x2CEEF0` | `dbgitem_channel_input`, `_measure`, `_draw` | read | Above (measured as name + `%.3f   999` + the bar). |
| `0x2CF4B0`, `0x2CF4E0` | `dbgitem_group_menu_on_action`, `_on_change` | read | The embedded menu's hooks: forward to the group item's `+0x4C` and `+0x54`. |
| `0x2CF510`, `0x2CF588` | `dbgitem_group_new0`, `dbgitem_group_new` | read | An item with an embedded menu (vtable `0x486388` at `+0x144`, the item at `+0x148`); with a head item, it is added first. |
| `0x2CF600` | `dbgitem_group_reset` | read | The selected sub-item's reset. |
| `0x2CF630`, `0x2CF650`, `0x2CF670`, `0x2CF6B0` | `dbgitem_group_add`, `_remove`, `_clear`, `_set_head` | read | On the embedded menu (clear keeps the head; set head removes the old head and adds the new one at 0). |
| `0x2CF730` | `dbgitem_group_input` | read | Above. |
| `0x2CF820`, `0x2CF850` | `dbgitem_group_on_action`, `_on_change` | read | Forward to the outer menu's action and change hooks. |
| `0x2CF880`, `0x2CFA50` | `dbgitem_group_measure`, `_draw` | read | Above; the measure also gives the embedded menu the outer MenuSys. |
| `0x2CFBA0`, `0x2CFC20` | `dbgitem_group_on_focus`, `_on_unfocus` | read | Selects the first (from below) or last (from above) sub-item and runs the embedded menu's push hook; unfocus its pop hook. |
| `0x2CFC50`, `0x2CFCA8`, `0x2CFCB0`, `0x2CFD30` | `dbgitem_swatch_new`; selectable (0); `dbgitem_swatch_measure`, `_draw` | read | Above (at least 29 high). |

## The debug front end (`0x1797C8`–`0x17FB40`)

**`DebugMenu`** (`fedebug_menu_new`, [frontend.md](frontend.md)): `+0x00` the track count, `+0x04` up to 256 tracks of 0x8C bytes (`+0x00` name, `+0x40` the world's code, `+0x80` the event, `+0x84` valid, `+0x88` flagged), `+0x8C04` how many, `+0x8C08` how many flagged, `+0x8C0C` tracks scanned, `+0x8C10` the background pictures (`+0` texture ids, `+4` count, `+8` shown, −1 none), `+0x8C1C` the row, `+0x8C20` the track, `+0x8C24` the board, `+0x8C28` the character, `+0x8C2C` the control map, `+0x8C30` the picture chosen, `+0x8C34` the playlist, `+0x8C38` the last kind per path, `+0x8C44` the network choice.

**The track scan** (`dbgfe_scan_tracks`): the 22 events' codes (`0x144C48`) are looked up as locations in `data/worlds/bam.big` (`dbgfe_find_locations`); each found one is a track (name and code `BAM`, its event, valid, flagged when the event's flag `0x144CC0` is 1 or it is event 14–16). `dbgfe_add_worlds_from_file` (no caller) would add worlds named in a text file (whitespace-separated, quotes allowed, paths and extensions cut) whose `data/worlds/<name>.big` exists, as event 22.

**Its tick** (`fedebug_menu_tick`): action 0x65 (Start) leaves: on row 14 the real front end (`+0x60` of the game manager = 1, `cPreFELoadScreen`), else the link set up (`fedebug_start_link`) and `cPreGameLoadScreen`. Commands come from action 0x3D; up/down move the row (15, wrapping) while no picture is shown, skipping Lobby (13) unless connected and Network (12) without a connection object. Left (2)/right (3) change the row's value:

| Row | Shown as | Changes |
|---|---|---|
| 0 | `Game Path: ` | the path (`0x535611`, 0–2, `fedebug_set_path`: each path keeps its last kind); path 0 needs the scan and picks a flagged track's event |
| 1 | `Game Mode: ` | the kind (0–6, the next the path allows, `newrace_set_kind`); the track moved to the next matching the kind; path 0 forces kind 4 and no AI |
| 2 | `Game Event: ` | the type (0–13, the next allowed) |
| 3 | `1st Time WC Flag: ` | player 0's career-new flag (path 0 only) and its event mark |
| 4 | `Track: ` (`%s (%s)` / `%s (%s-%s)`) | path 0: the next or previous flagged track; else the next or previous matching the kind (filters: kind 0 events 0–4, 1 5–7, 2 8–10, 3 11–13, 4 flagged, 5 and 6 14–16), the kind moved on when none matches; event 22 (the debug track) set by name |
| 5 | `Character: ` | slot 0's character, 0–9 |
| 6 | `Control Map: ` | player 0's byte 13, 0 or 1 |
| 7 | `Board: ` | always back to 0 (`Board`) |
| 8 | `Number of AI riders: ` | 0 … `fedebug_max_ai` |
| 9 | `Screen Calibration: ` | the picture, −1 … count − 1; while one is shown the screen is only the picture |
| 10 | `HDTV: ` | the graphics device's progressive flag: `Off (NTSC)` / `On (480p)` |
| 11 | `Playlist: ` | the sound object's playlist (`playlist_load`) |
| 12 | `Network: %s` with the console's address | `Disabled`, `Host`, `Join`, `NetGui`, `DNAS`: sets `0x534530` (1 for Host or Join) and `0x534538` (host); connects or disconnects; select on NetGui boots `NTGUI_EU.ELF`, on DNAS authenticates |
| 13 | `Lobby` | select shows the lobby menu (the module's `+0x14` = `+0x10`) |
| 14 | `Real Front End` | |

Under them `press <start> to play` and `Anims: 7`. After any left/right the board and the character are read back.

**`LobbyMenu`** (`lobbymenu_new`): `+0x04` the state (0–0x18), `+0x08` its own MenuSys, the online debug menus ([fe-screens-3.md](fe-screens-3.md): login method `+0x70`, `Continue` `+0x604`, persona `+0x74C`, room `+0xD2C`, occupants `+0x1044`, chat `+0x1534`, challenge `+0x18C0`, abort `+0x1AAC`), `+0x1C04`/`+0x1C08` the name and password, `+0x1C0C` the challenger, `+0x1C10` the channel, `+0x1C14` the error; it registers itself at gp+0x1E20. Its tick runs the connection, the lobby, its MenuSys and **the step** (`lobbymenu_step`): connect, start the lobby, show the menu each state asks for, keep the room and occupant lists filled, and in state 0x10 wait for the peer's channel, make the game comm and start `cPreGameLoadScreen`. Lobby events (`lobbymenu_handle_event`) move it on: 0xC9 connected (login menu, or with the game manager's `+0x74` set a login with its saved name and password), 0xCB login, 0xD4/0xD6/0xD8 personas, 0xDA rooms (with `+0x74` joins `A.West`), 0xDC occupants, 0xEC a challenge (shown, or declined when not in the occupants list), 0xED/0xF0/0xF1 aborted, 0xEF the game (`lobbymenu_setup_race`: Multiplayer path, kind 4, no AI, event 0, slots 2–5 cleared, pads 0 and −1, link on as host or client by the lobby, the peer's address), 0x102 an error (`Continue`, then a state per step), 0x115 disconnected. **Its draw** names the state: `Connecting to network`, `Connecting to lobby`, `Creating account`, `Authenticating account`, `Selecting Persona`, `Creating Persona`, `Deleting Persona`, `Selecting Room`, `Waiting for reponse`; for the game `Play Game!`, `Host/Client:`, `Host Address:`, `Client Address:`, `Opponent:`, `Seed:`, `Game:`; and the errors `Challenge Declined!`, `Error Connecting!`, `Disconnected from server!`, `Error Creating Account!`, `Error Authenticating Account!`, `Persona Error!`, `Error Entering room!`, `Error Issueing Challenge!`.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1797C8` | `dbg_print_stub_1797c8` | read | Varargs, returns: a print compiled out. |
| `0x179808` | `fe_unit_static_init` | read | The unit's static initialiser (runs at boot): header constant vectors at `0x4C5990`–`0x4C5A80` from gp−0x5C34… (0.499868, 0.129517, 0.224269, …); nothing reads them. |
| `0x17A018` | `fe_unit_static_ctor_call` | read | Calls it with (1, 0xFFFF) from the constructors list. |
| `0x17A038` | `dbgfe_event_flagged` | read | An event's flag (`0x144CC0`) is 1, or it is 14–16. |
| `0x17A098`, `0x17A128` | `dbgfe_next_flagged`, `dbgfe_prev_flagged` | read | The next/previous flagged track after n, wrapping; −1 with none. |
| `0x17A1C8` | `dbgfe_track_matches` | read | Track n valid for kind filter 0–6 (above; jump table `0x45CA20`). |
| `0x17A290`, `0x17A338` | `dbgfe_next_matching`, `dbgfe_prev_matching` | read | The next/previous track matching the kind, wrapping; −1 with none. |
| `0x17A3E8` | `dbgfe_add_worlds_from_file` | read | Above. No caller. |
| `0x17A6A8` | `dbgfe_scan_tracks` | read | Above. |
| `0x17A8A0` | `dbgfe_world_exists` | read | Whether `data/worlds/<name>.big` holds the name as a location. |
| `0x17A9E8` | `dbgfe_find_locations` | read | (menu, n, (name, found) pairs, code): when any name isn't listed yet, asks the world's `.big` (`world_sdb_find_locations`) which exist, clearing those already listed. |
| `0x17AC38`, `0x17AC50`, `0x17AD08` | `dbgfe_backs_new`, `_delete`, `_select` | read | The picture list: empty; each texture released (device `+0x194`) and freed; select n (−1 out of range). |
| `0x17AD38` | `dbgfe_backs_load` | read | `data/textures/backs.ssh`: each image made a texture (`back`, device `+0x174`). |
| `0x17AE70` | `dbgfe_backs_draw` | read | The shown picture over the whole 640 × 480 screen, grey 128. |
| `0x17B550` | `fedebug_menu_tick` | read | Above. |
| `0x17C668` | `fedebug_menu_draw` | read | The rows above (the selected row red (0.78, 0, 0), the others grey 0.78; Network and Lobby grey 0.39 without a connection object), or the picture. |
| `0x17D078` | `fedebug_set_path` | read | Above. |
| `0x17D118` | `fedebug_start_link` | read | With `0x534530`: the peer is `10.10.53.35` if this console is `10.10.53.25`, else `.25`; opens the channel (host by `0x534538`, port `0x53453C`), ticks until it connects, makes the game comm, starts voice for the console's address. |
| `0x17D228` | `fedebug_max_ai` | read | (path, kind): 0 for kinds 0, 4–6; 1 for 1–3; otherwise 5 (4 on path 2). |
| `0x17D270` | `dbgnet_continue_new` | read | A menu (vtable `0x46D380`) with one back item, `Continue`. |
| `0x17D2D0` | `lobbymenu_net_event` | read | From the lobby's tick: the lobby menu's event handler when one exists, then `0x258F58`. **Runs in retail online** (no lobby menu there). |
| `0x17D308` | `lobbymenu_new` | read | Above. |
| `0x17D420` | `lobbymenu_delete` | read | Its menus, strings and MenuSys destroyed; gp+0x1E20 cleared. |
| `0x17D6F8` | `lobbymenu_tick` | read | `comm_tick`, the lobby's tick, `menusys_input`, `lobbymenu_step`. |
| `0x17D760` | `lobbymenu_handle_event` | read | Above. |
| `0x17DAA0` | `lobbymenu_on_error` | read | Keeps the error; by the state, `Continue` with the state to go to (0x12–0x18), or a new login with `+0x74`. |
| `0x17DB88` | `lobbymenu_step` | read | Above. |
| `0x17DEE0` | `lobbymenu_setup_race` | read | Above. |
| `0x17E0A0` | `lobbymenu_create_account` | read | (name, password): the account (`please@get.lost`, born 1950) sent; state 4. |
| `0x17E188` | `lobbymenu_login` | read | (name, password); state 5. |
| `0x17E230`, `0x17E298`, `0x17E300` | `lobbymenu_create_persona`, `_delete_persona`, `_select_persona` | read | States 8, 9, 7 with the lobby's commands `0x25CEE0`, `0x25D150`, `0x25CA50`. |
| `0x17E368` | `lobbymenu_join_room` | read | State 0xB, `0x25D528`. |
| `0x17E3D8`, `0x17E428` | `lobbymenu_wait`, `lobbymenu_open_chat` | read | State 0xD; state 0xE and the chat menu. |
| `0x17E488` | `lobbymenu_send_chat` | read | The occupants again (0xC), the text sent (`0x25A808`). |
| `0x17E500` | `lobbymenu_challenge` | read | State 0xD, a challenge to the chosen player (`0x25F880`). |
| `0x17E560`, `0x17E5C8` | `lobbymenu_decline`, `lobbymenu_reply` | read | Back to the occupants (0xC), the challenger answered with `0x25F950` / `0x25F350`. |
| `0x17E638` | `lobbymenu_draw` | read | Above (jump table `0x45D070`), the MenuSys and the console's address. |
| `0x17F340`, `0x17F570` | `fedebug_comet_tick`, `fedebug_comet_draw` | read | A decoration: two phases advance by 0.005 and 0.009, two more by (sin + 1.9) × 0.032, all wrapped to ±π; twice a tick a point (sin × 20 + 550, sin × 20 + 420) goes into a ring of 64; drawn as 6-pixel squares fading with age and a 12-pixel head. |
| `0x17F8A8` | `fedebug_module_delete` | read | The module base's vtable back; freed on flag bit 0. |
| `0x17FAD0` | `fedebug_module_enter` | read | `0x369AC0` on the graphics device, gp+0x124C cleared, a black clear colour. |
| `0x17FB20` | `fedebug_module_may_leave` | read | `0x231CE0` nonzero. |
| `0x17FB40` | `fedebug_module_leave` | read | Both menus deleted, the game manager's `+0x7C` and `+0x80` cleared, the two textures released, the font freed. |

## Corrections to other docs

- [network.md](network.md), *The framework*: `MenuSys` is open when not empty **and** enabled (`+0x54`); the "text" kind (`dbgitem_text_new`, vtable `0x486700`) is a back item, whose select pops its menu; the kinds listed as not read are a toggle (`0x4867F0`), a signed-byte integer (`0x486570`) and an angle shown in degrees (`0x486480`); 7 (Escape) answers 2, closing every menu, and only command 8 pops one.
- [frontend.md](frontend.md), *The debug front end*: `0x17AE70` is not a text helper but the chosen calibration picture's draw; `0x17F340`/`0x17F570` are a decorative comet, not a text tick and draw; the rows are fifteen (table above), not only `Game Path`/`Mode`/`Event`; the debug menu's tick leaves on action 0x65.
- [fe-screens-3.md](fe-screens-3.md): `0x1DCD48` (`fedebug_module_destroy`) is `DebugMenu`'s deleting destructor (vtable `0x46D3D8` `+0x0C`; it frees the picture list at `+0x8C10`), not the module's.
- [scripts.md](scripts.md): `0x2D00F8` is the colour item's input (vtable `0x486278` `+0x14`).

## For the port

Nothing here changes the retail game: the menus never open, so their values stay the image's defaults (already listed in [network.md](network.md)); `menusys_input` returns at once on the empty stack, so action 0x3D is never consumed; the static constructors' constants have no reader; `lobbymenu_net_event` only forwards events online. The debug front end and its race set-up (one human, World Circuit free ride) are not reachable.
