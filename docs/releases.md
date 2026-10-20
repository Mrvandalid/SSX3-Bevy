# The releases of SSX 3 for the PS2

The port reads three releases (2026-10-18): **PAL 1.00** (its reference: the traces, the literals, every address in `docs/code/`), **PAL 2.00** and **NTSC-U**. Other PS2 releases (Japan, Korea) and other consoles are out of scope (`docs/todo.md`). The faithful checks stay on PAL 1.00.

## The images

| | PAL 1.00 | PAL 2.00 | NTSC-U |
|---|---|---|---|
| Serial | SLES-51697 | SLES-51697 | SLUS-20772 |
| `SYSTEM.CNF` | `BOOT2=cdrom0:\SLES_516.97;1`, `VER=1.00`, `VMODE=PAL` | the same with `VER=2.00` | `BOOT2=cdrom0:\SLUS_207.72;1`, `VER=1.00`, `VMODE=NTSC` |
| Executable | `SLES_516.97`, 3,889,248 bytes, PCSX2 CRC `CE942B2A` | `SLES_516.97`, 3,889,376 bytes, `2326C5C8` | `SLUS_207.72`, 3,890,784 bytes, `08FFF00D` |
| Image | 3,320,938,496 bytes, CRC32 `69f9ab76` | 3,320,938,496 bytes, `fb5a941e` | 3,005,415,424 bytes, `a741bebf` |
| Languages | English (American), French, German, Spanish | the same | English only (`*AMER.LOC`, `ENGLISH.BIG`) |
| Install (`GameData::files`) | 10,120 files, 3,491,837,295 bytes | 10,120, 3,491,837,755 | 9,931, 3,176,371,754 |

`ssx3_formats::release::Release` tells them apart by the executable `SYSTEM.CNF` boots and its CRC; `installer::check_image` accepts the three and names anything else (another version's CRC, another release's executable by the volume name, other consoles).

## The data (`ssx3-extract release-files <iso a> <iso b>`, by size and hash through the data layer)

| Folder | PAL 2.00 against 1.00 | NTSC-U against PAL 1.00 |
|---|---|---|
| `DATA/WORLDS` (6), `DATA/CHAR` (8,063), `DATA/SCRIPTS` (748), `DATA/UI` (73), `DATA/FONTS`, `DATA/BE`, `DATA/ICON` | identical | identical |
| `DATA/AUDIO` | identical (1,104) | 927 identical; `FRENCH.BIG`, `GERMAN.BIG`, `SPANISH.BIG` (177 files) absent |
| `DATA/LOCALE` | all 20 tables differ (text fixes; sizes of `CMNAMER`, `CMNGRMN`, `CMNSPAN` changed) | the five `*AMER.LOC` differ (US English), the other 15 absent |
| `DATA/MOVIES` | 12 identical; `NFSXSELL.MPC`, `ST3XSELL.MPC` (adverts) differ | 1 identical; 13 differ (NTSC encodes, bigger) |
| `DATA/TEXTURES` | identical | `EFFECTS.SSH` differs (195,200 bytes against 195,744) |
| `DATA/CONFIG` | identical | `SLESOVF.BIG` is `SLUSOVF.BIG` (the online overlay; the port doesn't read it) |
| `DATA/MODULES`, `NETGUI` | `MESSAGE.TXT`, `NTGUI_EU.ELF` moved into `NETGUI/` | `SPDUART.IRX` (modem) added, `DRTYSCKF.IRX`, `VOIPF.IRX` differ, `NTGUI.ELF` in place of `NTGUI_EU.ELF`, `BG.RGB` for `BG_PAL.RGB`, `PAD0.000` padding, `CNF/DIAL_SPD.CNF` |

So the worlds, riders, animations, scripts and UI layouts are byte-identical in all three; only text, movies, one texture file and the languages differ. The port reads every one of these through its data paths, so nothing changed there but the executable's name (`release::exe_path`).

## The executables (`ssx3-extract release-map <exe a> <exe b> [<out.rs> <NAME>]`)

Functions are found in each as the code map finds them and matched by their code with relocation masked (`jal`/`j` targets, `lui` pairs making an address in the image, gp offsets): bodies unique to both first, then the calls from matched identical bodies, then the functions between two matches in order, then leftovers identical in body. A matched pair whose words differ beyond relocation (a `jal` to a function matched to the other's target, offsets by one of the map's displacements) is a code change. Data is matched from the addresses matched identical bodies make at the same instruction; runs of one displacement make the ranges, split where the words agree best.

| | PAL 2.00 | NTSC-U |
|---|---|---|
| Sections | the same; `.text` +128 bytes, `.rodata` +32; everything after the first change moves 32–168 bytes | `.text` +1,024, `.rodata` +656, `.lit4` +8, `.sdata` −24; moves 0.4–1.7 KB |
| gp | `0x4A2AF0` (PAL 1.00 `0x4A2A70`) | `0x4A30F0` |
| Functions | 13,138 / 13,141; 13,109 matched, **13,096 identical**, 13 changed; 29 of PAL 1.00's unmatched (the options screens' constructors, rebuilt), 32 of 2.00's | 13,138 / 13,145; 13,135 matched, **13,108 identical**, 27 changed; 3 unmatched (`timer_add_callback` split differently; `net_country_code`), 10 new (the progressive-scan screens) |
| Data | 106,104 of 106,120 words agree (pointers moved); 16 differ (strings) | 106,037 agree; 83 differ (the video modes, strings, a few gp words) |
| Map | 27 ranges | 51 ranges |

The maps are `crates/ssx3-formats/src/release_maps.rs` (addresses only; regenerate with the tool, run from the repository's root). `elf::Image` knows its release by its CRC and reads tables by PAL 1.00 address through the map (`Image::fixed`, `fixed_u32`; `None` where the bytes don't lie in one range); a pointer read from the image is followed in the image's own addresses (`Image::read`). Checked (`crates/ssx3-formats/tests/releases.rs`): all 25 tables the port reads agree word for word with PAL 1.00's in both releases. `crates/ssx3-rider/tests/literals.rs`: all 510 of the simulation's float constants that PAL 1.00 keeps in its data are the same at the mapped places in both.

**The simulation is unchanged.** No function of the riding, physics, tricks, AI, race, camera, scripts, sound engine or renderer changed in PAL 2.00; in NTSC-U only the display's set-up, the fog's frame copy, the movie player and the front end did. `ride-sim --race` on BAM's locations 8 and 16 (and 9) gives the same results to the line from all three images.

### What changed, function by function

PAL 2.00 (addresses PAL 1.00's):

| Function | Change | The port |
|---|---|---|
| `fe_brag_new` `0x192D38` | the bragging rights' state id 21 (was 20) | done: `frontend::id::BRAG_V2` (the flow treats 21 as 20; its menu memory slot and the `+0x44` the back clears from 20 follow the id) |
| `ov_rivalpre_transition_in` `0x1FD368` | the points challenges of peaks 2 and 3 (types 10, 11) say `kT_HELPMakeWayDnMtn`, peak 1's `kT_HELPMakeWayDnSlope` (PAL 1.00: Slope for all) | done (`overlay.rs`) |
| `music_play_named` `0x28F1A0` | clears the sound object's `+0x6280` (PATH's volume on) before starting a song | nothing to do: the port never applies PATH's volume to the main stream (the flag's clear state) |
| `fe_options_event` `0x1889F0` | the cheat code's keyboard made with every pad (0xF; was the state's `+0x15`) and its `+0x44` = −1 | nothing to do (read 2026-10-21): the options' `+0x15` is `uistate_new`'s 0xF (no caller sets it), and the new store is a byte (`sb` at `0x188AB4` there) of the 0xFF `uistate_new` already left; the port passes 0xF |
| the options screens' constructors and destructors (`0x1DDF30`–`0x1DE7D0`), `0x1D23C8`, `0x1D93F0`, `0x1DDDC0` | rebuilt (new 8-word functions between them) | not ported code; to read if a difference shows |
| `map_event` `0x2018F0` | relocation only (two alignment `nop`s gone) | — |
| `lobby_on_message`, `net_watch_connect`, `preproc_next`, three library functions | online and library | not the port's |

NTSC-U:

| Function | Change | The port |
|---|---|---|
| `system_init` `0x31A878` | `0x3E6278(1)` (PAL 2): the video standard; `timer_install(60)` the same | the logic ticks at 60 Hz on both: nothing to do |
| `renderer_video_modes_init`'s table `0x44B040` | all 8 modes 512 × **448** (PAL 512 × 512) | done: `Release::frame_height`, the `authentic` render scale |
| `main_loop` (unchanged) at a 60 Hz display | one pass, one draw and one audio frame per tick (PAL: 5 in 6) | done: `ssx3_audio::frame::Pacing::frames_hz` (60), the authentic rate cap |
| `0x14F4F8` (the options' defaults) | no language from the console; bit 19 cleared: **miles an hour** (PAL: km/h) | done: `optscreens::game_defaults_of`, `draw::options_start` |
| `fe_optgame_setup` `0x188F98` | no language row (`+0x48` = −1), item `2` hidden and passed over, `Menu` on item 1 | done (`optscreens::game_setup`) |
| `fe_screenpos_update` `0x1DF098` | the screen position's y within ±20 (PAL ±30) | done |
| `gfx_frame_swap` `0x382630`, `renderer_set_video_mode` `0x37B8D8`, `exec_start`/`exec_stop` | the NTSC display (DISPLAY1/SMODE2, 480p); read 2026-10-21 (`0x382AF0` there): the interlaced DISPLAY1 is DX = 8x + 641 (PAL 666: the constant 5.0 for 30.0), DY = 50 − 2y (PAL 75 − 2y), DH = 448 × 2 − 1 from the frame's height; the 480p branch (`+0x5A4C`) only after the progressive prompt's yes | done: the screen position's shift is 2y lines of the release's frame (`Position::shift`, y/224 of NTSC's height), the constant offsets placing the picture on the set as PAL's do; 480p a display mode, [accepted] with the prompt |
| `fog_draw_view` `0x36A6C8` | the depth-to-alpha copy in one pass (PAL two halves) for the 448-line frame | nothing to do (read 2026-10-21, `0x36AC00` there): PAL copies twice, `fog_copy_depth_to_alpha` with the frame's height at the frame and Z bases and again at both + width ÷ 8 (the lower half); NTSC-U once with twice the height from the bases, the same buffer whole; the port's fog reads the depth itself |
| `movie_player_begin` `0x253090` | no vertical scale (PAL scales the movie to its 512 lines) | nothing to do (read 2026-10-21, `0x2536C8` there): PAL sets the video texture at (0, 0) scaled by the frame's width and height over the movie's; NTSC-U keeps `vidtex_init`'s (`0x253EE8`) centred, scale 1 placing, and its movies, as PAL's, are 512 × 448 (`DATA/MOVIES`, the sequence headers), so both fill the frame, as the port fits the movie to the picture |
| `InitLoadScreen` `0x232338`, `startscreen_load` `0x232A60`, new `0x245228`–`0x246268` | the start-up's **progressive scan** prompt (`cFEStateProgressiveVerifyPS2`: "Do you want to display the game in Progressive Mode?"); read 2026-10-21: `InitLoadScreen` (`0x232348` there) sets its object's `+0x04` to 1 when port 0 gives its values (11 or more) with Triangle (value 8) and Cross (10) held, and `startscreen_load` (`0x232B28`) pushes the prompt (a 0x48-byte state, vtable `0x47CA18`) when its `+0x18` is 2, the memory card's state when it is 0 (how the flag reaches `+0x18` is unread); the answers' messages `0x245F50`, `0x246098` | [accepted]: a display mode, the port's display settings stand for it (AGENTS.md) |
| `iop_load_modules`, `dnasman_start_auth`, `net_lang_code`, `net_country_code`, lobby | the modem (`SPDUART.IRX`), region codes | online: not the port's |
| `0x14F4F8`'s options block | the options at `+0x5610` (PAL `+0x5010`): the object grew 0x600 bytes | the port's card keeps its own layout |
| `inputvm_run`, `preproc_next`, `fe_netcfg_list`, `0x3760B8`, library | relocation or online | — |

## What the port does by release

- **Detection**: `release::detect(root)` (the dump's or the image's executable, by CRC; remembered by root and image), `release::current()` for the installed data. Every reader of the executable goes through `release::load_exe`/`exe_path`.
- **The first-run screen** accepts all three, names the release, needs the release's install size.
- **Online**: the data hash uses the release's own executable, so players of different releases don't share races.
- **Shown**: PAL 2.00's renders are byte-identical to PAL 1.00's (`--frontend --frames 6000`, `--ride 8 --auto --frames 3000`, `--motion tick`, from the images); NTSC-U's race differs only in the speedometer's unit (MPH), its boot movies are its own (longer NTSC encodes, so at frame 6000 the intro still plays), and its music's intensity rises a little faster (an audio frame every tick).

## Needs PCSX2

Listed in [pcsx2-checklist.md](pcsx2-checklist.md) §5: the NTSC display (the screen position's shift on a 448-line frame, the progressive-scan prompt and when it shows), the NTSC fog against PAL's, the NTSC main loop really drawing every tick (the passes' counter `0x50A4A8` against the ticks), the NTSC movies' timing, PAL 2.00's bragging rights' back and menu memory with id 21. No trace of either release has been recorded; the maps would give the probe its addresses (`.bss` is mapped too, by the same displacement as the data before it).

## Tools

- `ssx3-extract release-files <iso a> <iso b>`: the data compared by folder.
- `ssx3-extract release-map <exe a> <exe b> [<out.rs> <NAME>]`: the executables compared, the changed functions with the catalogue's names, the data that differs; with `SSX3_RELEASE_PAIRS=<csv>` every matched function pair. `release_maps.rs` is the two outputs together.
- Tests with the images: `SSX3_ISO` (PAL 1.00), `SSX3_ISO_PAL_V2`, `SSX3_ISO_NTSC_U` (`installer` tests, `tests/releases.rs`, `literals.rs`).
