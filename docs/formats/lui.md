# Menus and screens (`.LUI`)

The UI engine's screen files (`DATA/UI/`), as the game's loader reads them ([docs/code/ui.md](../code/ui.md), *The UI engine*). Community notes: SSX-Library `SSX3/LUIHandler.cs`, [SSXModding/threeui](https://github.com/SSXModding/threeui). Parser: `ssx3_formats::lui` (the header, the texture and font tables, the anims, the screens unpacked into their objects and threads' frames, and `name_hash`); what the engine does with them is in [docs/code/ui.md](../code/ui.md), *The screen engine at run time*.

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
- **Textures:** a count (OV: 150), then 24-byte records: `+0x00` the image's hash, `+0x05` (a byte) the image index in the `.SSH`'s directory (`+0x04`, `+0x06`, `+0x07` unused), `+0x08`–`+0x14` four floats, the rectangle as fractions of that image: left, top, right, bottom (OV's HUD pieces sit on images 3 `hud_text1` and 4 `hudelem`, both 256 × 256). `ui_textures_load` (`0x397C88`) uploads every image of the `.SSH` (`UITPage`, the graphics manager's `+0x174`) and builds 32-byte records (`UITextureELs`): `+0x00` the page, `+0x04`/`+0x08` 1.0, `+0x0C` the record's second float, `+0x10` the first, `+0x14`, `+0x18` the third and fourth, `+0x1C` the hash. `ui_texture_find` (`0x397ED0`) returns a record by hash; `0x397F08` its page.
- **Fonts:** a count, then (u32 hash, u32 length, `length` bytes holding the NUL-terminated name, padding after the NUL): OV names `fefont` and `hudfont` (the files in `DATA/FONTS`). The font manager (the game manager's `+0x88`) holds up to four (`+0x34` the count, 12 bytes each: hash, name, font); `ui_fonts_from_lui` (`0x398038`) reads the table, `ui_fonts_load` (`0x3980B8`) loads each (`UI Font`, 0x84 bytes, `0x391138`), `ui_font_find` (`0x397F40`) finds one by hash.
- **Anims:** a count (OV: 353), then records: `+0x02` u16 the frame count, `+0x04` the channel count, `+0x08` the anim's id, `+0x0C` the record's size, `+0x10` the channels. A channel: `+0x00` u16 0x51, `+0x02` u16 the channel id, `+0x04` u16 its size, `+0x06` u16 the key count, `+0x0A` s16 the first value, then (u16 frames, s16 value) per key; the value is interpolated linearly across each key's frames (`ui_anim_channel_value`, `0x396D18`).

**Objects** (in a screen's data, at its objects offset): a count, then records, each `+0x00` u16 the type, `+0x02` u16 the record's size, `+0x04` the object's hash, `+0x08` a flags word (bits 0–4 → the element's flags 8–12, its layer less 9; bit 6 → flag bit 0, a menu running down; bit 7 → flag bit 7, wrap; bit 9 → flag bit 6, drawn), `+0x0C` ten u16 thread frames, one per event (0xFFFF none: focus, focus lost, chosen, back, option, misc, then a menu's moves), `+0x20`… per type (`ui_element_load`, `0x39F950`, keeps a pointer to `+0x0C`). By type (`ui_object_new`, `0x39CBC8`; each tag is its allocation tag):

| Type | Tag | Size | Its record |
|---|---|---|---|
| 0x10 | `cUIGroup` | 0x90 | `+0x20` a count, `+0x24` the children's hashes: they move under the group |
| 0x11 | `UIIcon` | 0x88 | `+0x20` flags (2 bits, the fit), `+0x24` the texture's hash, `+0x28`/`+0x2A` u16 width and height in hundredths of a pixel (`ui_icon_load`, `0x3984E8`) |
| 0x12 | `UIListBox` | 0x31C | `+0x20` 2 bits, the font; `+0x22` bit 0 a shadow, its colour `+0x24`–`+0x27` (`ui_listbox_load`, `0x399370`; [ui.md](../code/ui.md), *Pairs, list boxes and progress bars*) |
| 0x13 | `UIMenu` | 0xA8 | `+0x20` a byte count, `+0x24` the items' hashes; `+0x95` the selected item |
| 0x15 | `UIPair` | 0x80 | two children's hashes at `+0x20`, `+0x24`: a label and its value |
| 0x16 | `cUISlider` | 0x90 | two children at `+0x24`, `+0x28` |
| 0x17 | `UIText` | 0xBC | `+0x20` 2 bits, the font (the engine's list: `fefont`, `hudfont`); `+0x22` bit 0 a drop shadow; `+0x24` the string key's hash; `+0x28`–`+0x2B` the shadow's colour (its last three bytes, R, G, B / 255) (`ui_text_load`, `0x39FF40`) |
| 0x18 | `UIVector` | 0x90 | `+0x20` s8 the vertex count, `+0x21` s8 the triangle count, `+0x22` bit 0 indexed (else a strip), `+0x24` three byte indices a triangle; the vertices' places and colours come from channels (`ui_vector_load`, `0x3A3010`) |
| 0x19 | `cUIProgress` | 0x88 | two children at `+0x20`, `+0x24`: the back and the bar |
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
