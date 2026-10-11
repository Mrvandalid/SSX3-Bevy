# The front end (first half): the FEModule, its flow and its menus

The menus between races (PLAN.md Phase A, first pass, 2026-10-06), `0x1797C8`–`0x1B8C80`: the debug front end and its two menus (`0x1797C8`–`0x180000`), then the front end's states as far as the start of the online lobby. The second half (`0x1B8C80` onwards: the lodge, the rewards rooms and galleries, the online main menu, the memory card states' shared base, the destructors) is another round; the flow below names the constructors it calls there. The UI engine, the state machine and its phases, screens, threads and elements are in [ui.md](ui.md); the screen files in [docs/formats/lui.md](../formats/lui.md); the career, money and unlocks behind the menus in [backend.md](backend.md).

Read: the FEModule (its load, enter, tick, draw, leave and the start-up movies), the flow that decides which state follows which, and every offline state's setup and choices. Skimmed: the online states (one row per family from their strings and vtables), the 3D rider view's internals, most draw helpers.

## The FEModule

`game_new_femodule` (`0x228280`, [main.md](main.md)) builds the full front end when the game manager's `+0x60` is set (it always is, except after the hidden title choice below), else the debug one (*The debug front end*).

**`femodule_new`** (`0x1A1D20`, 0xB5AE0 bytes, tag `FEModule`): `femodule_base_new` (`0x195730`: the mode base `0x231CC0`; a camera view at `+0x10` (`cam_view_new`, then `cam_view_setup` with 5.0 and two gp constants); the rider views at `+0xB0` (`0x1A03F8`); the outfit file cache at `+0x1A70` (`0x19CE28`); the UI engine (`UIEngine`, 0x70 bytes, at `+0x0C`); the particle textures (`FXLoader FE`) at `+0xB5AA0`), its vtable `0x46D400`, two online objects at `+0xB5AB0` and `+0xB5ABC` (`0x263388`, `0x2636C0`).

| Field | |
|---|---|
| `+0x0C` | the UI engine (engine `+0x00` the flow object, `+0x0C` the input, `+0x14` the sounds) |
| `+0x10`, `+0x50`, `+0xA0` | the camera view, its lights, its vtable (`0x46D518`; `+0x1C` stepped each tick) |
| `+0xB0` | **the rider views**: two of 0xCE0 bytes, one per player (`0x19E408`; below) |
| `+0x1A70` | the outfit file cache (`BoltFileIndexManager`, below) |
| `+0xB5AA0` | the front end's particle textures |
| `+0xB5AB0`, `+0xB5ABC` | online objects, ticked while online (`0x263550`, `0x263A18`) |
| `+0xB5AD4` | the movie playing (`MoviePlayer`, 0x44 bytes), or 0 |
| `+0xB5AD8` | the movie may be skipped |
| `+0xB5ADC` | frames to skip after a movie (1; the draw counts it down) |

Its mode vtable ([main.md](main.md), *The modes*): `+0x0C` destroy `0x1A1D88`, `+0x14` load `femodule_load`, `+0x1C` leave `femodule_leave`, `+0x24` may leave `femodule_may_leave`, `+0x2C` enter `femodule_enter`, `+0x34` tick `femodule_tick`, `+0x3C` draw `femodule_draw`, `+0x44` the first state `femodule_first_state`.

**The load** (`femodule_load`, `0x1A1EF8`): the load indicator's progress steps (3.5, 20, 50, 75, 99, through `0x317278` on the manager's `+0x38`); the outfit tables (Bolt interface: `0x14BD78`, `0x14AF10`); the strings (`0x195C18`); `ui_engine_load("data/ui/fe")` (`FE.LUI`, `FE_1.SSH`); the rider anims (`0x1A2B38`: `data/char/anm.big` through an `AdfDataSourceFE`); the outfit cache's and the rider views' loads; **the camera** (the game manager's `+0x7C`, the FEModule itself: its view's `+0x30`–`+0x4C` set to (0, 0, −195), (0, 0, 1) and (0, 1), then its `+0x1C`); the engine's input (`FEUIInput`, 0x1C bytes, vtable `0x46CE10`, the same class as the overlays' `OVUIInput`), **the flow object** (`FEUICustom`, `fe_custom_new`), the sounds (`FEUISound`, 8 bytes, `0x1A2E58`), the strings and fonts from the game manager (`+0x8C`, `+0x88`); the irradiance data (`0x5041F8`); `audio_fe_enter`.

**The enter** (`femodule_enter`, `0x1A1DF8`): the very first time (gp−0x1728, 1 in the image) it commits the back end's three modes' interfaces (`0x14DE28` with 0, 1, 2) and clears the 32 bytes at `0x5302B8`; then the back end's mode 0 (`be_set_mode`, [backend.md](backend.md)), `0x369AC0`, `0x195E90`, three gp flags cleared, the light colour cleared, the menu memory reset (86 bytes, below), and the first state (`femodule_first_state`).

**The first state** (`femodule_first_state`, `0x1A2C78`): the background (`cFEStateBackground`, 0x48 bytes, vtable `0x46B898`, its setup `fe_background_setup` (`0x194560`) loads `snowanim` and plays its thread 0, which loops at frame 600) goes on as a resident state; then, by **where the front end resumes** (gp−0x172C, `0x4A1344`, set by `0x1DCD00` from the overlays: `0x1F7328`, `0x233310`, `0x263A18`): 0 the title; 39 the lodge (`cFEStateLodge`, `0x1F3748`; gp−0x1718 = 1, *in the lodge*); 52 `cFEStateRelogin` (0x6D4 bytes, `0x1D5080`: back to the online lobby; the network's session state reset, the Network interface's `0x14ECA0(0)`, and modes 1 and 2 committed). The resume value then returns to 0.

**Back from a Quick Play race** (read 2026-10-11). Only the lodge's yes/no (`0x1F7328`) and the online peer (`0x263A18`, via `0x1DCD00`) set the resume value; `feload_load` only reads it. So Quick Play's ways out of a race all come back to **the title**: the pause menu's Quit to Main (dialog 24) and the standings' Quit (dialog 24) answer Yes with `race_leave(…, 0)` (`0x230478`: the replay's end, GameModule state 6, then PreFELoad as the next mode; with 1 PreGameLoad instead), and the front end is entered anew: `femodule_enter` makes the menu memory again (`fe_menumem_alloc` `0x1A0680` frees the old, allocates 86 bytes and clears them), so every menu starts from its first item, and `femodule_first_state` pushes the title (the five-second wait only after boot). What the back end holds stays: NewPlayer's slot and character, NewRace's event, the career's banks and the records (the character select puts its cursor on the slot's character). **Next Event** (the standings' option 3 in Quick Play) is the other way: the replay ended, gp−0xB5C = 1 and overlay 33, **the map object in mode 1** over the race (`map_event` `0x2018F0`): at level 2 an open event is accepted, `be_set_mode(0)`, the entry written into NewRace (event, kind, type; gp−0x1F38 = 1) and committed, the rules' 32 bytes at `0x5302B8` cleared when the kind changed, and **`race_leave(…, 1)`: PreGameLoad, cGameLoadScreen and the next race at once**, without the front end; back at level 0 closes the map (`0x2018B0`) and the standings come back.

**The tick** (`femodule_tick`, `0x1A27D8`): nothing while `+0xB5ADC` is set. After the mode base's tick (`0x231D08`), **the movies**: with none playing and one pending (gp−0x1724, `0x4A134C`, 7 in the image: bits 1 EA BIG, 2 THX, 4 the intro), a `MoviePlayer` (`0x252D90`) starts, the music pauses, and the first pending bit chooses `data\movies\eabig.mpc`, `thx.mpc`, or the intro: `intro_dj.mpc` when the language (bits 22–24 of the options word `0x535010`) is 0 and `0x289B08` on the sound object says so, else `intro.mpc`; only the intro may be skipped. Each bit is cleared as its movie starts. While one plays: when it ends (its first word 0), or, when skippable, either pad presses `UIStart` or `UINext` (actions 0x70, 0x7A: Start or Cross; `0x320710`), it is stopped (`0x252DE0(…, 3)`), `+0xB5ADC` = 1, and the music resumes once no movie is pending. With none: the UI engine's tick (unless the manager's `+0x04` asks to leave, which sets `+0x08`), the camera's step, the outfit cache's tick (`0x19D288`), the rider views' tick (`0x1A0640`), the front end's async loader (`0x1A3A28`, while the manager's `+0x11C`), and online, the two online objects and `0x25A978`.

**The draw** (`femodule_draw`, `0x1A2240`), once the graphics manager's `+0x8C` allows a frame: during a movie, the movie's frame (`0x253368`); with a movie pending but not started, a black quad over the screen; otherwise the 3D pass (begin, the camera view at `+0x10`, the lights at `+0x50`, the default render state with Z test 3 and alpha blending, the UI engine's 3D models (`0x397B68`), **the rider views** (`0x1A05D0`)), the end of the 3D pass, then `ui_engine_draw` (the 2D menus over it), and **the audio's tick** (`audio_tick`): in the front end the audio is ticked from the draw.

**Leaving** (`femodule_leave`, `0x1A21C8`): the rider anims released (`0x1A2BF8`), the rider views and the outfit cache freed, the irradiance data released, the camera and the light pointers cleared, `audio_fe_leave`. **May leave** (`femodule_may_leave`, `0x1A2160`): once the mode base agrees (`0x231CE0`), any movie is stopped, the pending movies cleared, and the menu memory freed.

## The flow (`FEUICustom`)

The engine's `+0x00` (`fe_custom_new`, `0x1A0758`, 0x14 bytes, vtable `0x46D450`): `+0x00` the engine, `+0x08` a byte per player, **the pads that player uses** (a mask; `0x1A1D08` reads it, `0x1A1CF0` sets it), `+0x0C` where the options were entered from (0x18 the options menu, 0x22 the device select), `+0x10` the transition (`cFEStateTransition`, 0x50 bytes, vtable `0x46B7C8`, a resident state: its setup `fe_transition_setup` (`0x1945C0`) loads `transition` (`+0x48`) and `whitefade` (`+0x4C`) and plays neither; its message (`fe_transition_message`, `0x1946E0`, `+0xC4`) 0 shows `transition`'s root and plays its thread 0 with the UI sound 0xF, 1 does the same for `whitefade` without a sound; its event by name (`fe_transition_event`, `0x194638`) `end` clears the state's drawn bit and that screen's root's, `start` sets them; the screens' threads send `start` at their frame 0 and `end` at their last). Its methods: `+0x14` sets `+0x0C`, `+0x1C` **an event by name** (`fe_custom_event`, `0x1A0800`: `whitefade` sends the transition message 1; a screen's event command, `ui_thread_cmd_event` `0x39C8F0`, goes first to its state's `+0x84` and, when that answers 0 (the base `0x3A5628` always does), here: so the main menu's `TransitionOut` thread, which sends `whitefade`, fades the screen white), `+0x24` **`fe_flow_next`**, `+0x2C` **`fe_flow_back`**.

**Every state's id** (its `+0x0C`, a small number, not a hash, in the front end) names it to the flow. A state's element handler (`+0x9C`) calls `fe_flow_next(state, choice)` on select (event 5), with the item's value (the element's `+0x18`) as the choice, and `fe_flow_back(state, choice)` on back (event 6); each returns the state to show next (pushed in place of the current one, `uistack_push_replace`) or 0, and may instead start a mode.

| Id | State (tag) | Constructor | Screen |
|---|---|---|---|
| 0 | `cFEStateTitle` | `0x194770` | `06title` |
| 2 | `cFEStateMainMenu` | `0x194A98` | `07main_men` |
| 5 | `cFEStateBonusMaterial` | `0x1954D0` | `146Bonusmat` |
| 8 | (profile select) | `0x18EAD0` | `05sel_prof` |
| 9 | `cFEStateCharSelect` | `0x181100` | `08sel_char` |
| 10 | `cFEStateCheatCharSelect` | `0x182290` | `131cheat_char` |
| 12 | `cFEStateCharSetup` | `0x182930` | `09set_char` |
| 13 | `cFEStateRiderDetail` | `0x1832A8` | `154rider_details` |
| 14 | `cFEStateCharEquip` | `0x198DF0` | `12equ_char` |
| 15 | `cFEStateRiderBio` | `0x190890` | `14rid_prof` |
| 16 | `cFEStateAudioOptions` | `0x196028` | `140audio` / `142audio_pda` |
| 17 | `cFEStateRequestLine` (the radio) | `0x196BC8` | `16radio` / `143radio_pda` |
| 18 | `cFEStateUberTrick` | `0x183B08` | `66ut_btnmap` |
| 19 | `cFEStateEventSelect` | `0x186680` | `femap_template` |
| 20 | `cFEStateRuleSelect`, `cFEStateBraggingRights` | `0x191398`, `0x192D38` | `11my_rules`, `65bragrights` |
| 22 | (multiplayer select) | `0x1A3088` | `86sel_multi` |
| 23 | `cFEStateMPCircuit` | `0x1A3250` | `108cct_select` |
| 24 | `cFEStateOptions` | `0x188810` | `18options` |
| 28–32 | `cFEStateOptionsGame`, `…Sound`, `…HUD`, `…Controller`, `…SaveLoad` | `0x188F58`, `0x18A290`, `0x18C120`, `0x18C690`, `0x18D278` | `19game_opt`, `141advsettings`, `21hud_opt`, `22control`, `25saveload` |
| 33 | `cFEStateOptionsDeviceSelect` | `0x18D828` | `120MCselect` |
| 35 | `cFEStateProfileLoad` | `0x18ECD8` | `93profile_load` |
| 36 | `cFEOptionsCredits` | `0x185A88` | `26credits` |
| 49 | `cFEStateNetConfig` | `0x1B3FB0` | `200net_config` |
| 53, 56, 65, 73 | online states (below) | `0x1AC048`, `0x1AD168`, `0x1B0F98`, `0x1A77D8` | |

The bragging rights (`cFEStateBraggingRights`, `0x192D38`, `65bragrights`) share id 20 with the rules: the flow treats them alike. Id 11 goes with 9 in the flow but no constructor in this half sets it. Ids met in the flow whose constructors lie in the second half: 39–47 the lodge and its rooms (`cFEStateLodge` `0x1F3748`, `cFEStateBuyAttrib` `0x1F4770`, `cFEStateLodgeRiderDetail` `0x1F4040`, `cFEStateRewardsRoom` `0x1D4C10`, `cFEStateMountainRoom` `0x1D26C0`, `cFEStateCareerStats` `0x1F54F8`, `cFEStatePeakRoom` `0x1D37C8`, `cFEStateTrophyRoom` `0x1D42B0`, the reward galleries `0x1D1170`–`0x1D1970`: posters, trading cards, concept art, videos, toys, cheat characters), `cFEStateOnlineMainMenu` (`0x1BFC00`), `cFEStateNetSSXWorld` (`0x1C1C98`).

**`fe_flow_next`** (`0x1A0868`), by the state's id and the choice:

| From | Choice | Next |
|---|---|---|
| 0 title | 0 | the transition's message 0, then the main menu |
| | 1 | **the debug front end**: the manager's `+0x60` = 0, the next mode `cPreFELoadScreen` (`0x232670`) |
| 1 | any | the main menu (its menu memory cleared) |
| 2 main menu | 5 | Bonus Material |
| | 9, 11, 22 | offline (`fe_set_online(0)`), the character select (player 0) |
| | 49 | online (`fe_set_online(1)`), the network setup (`cFEStateNetConfig`, 0x91C bytes) |
| | other | gp−0x171C = (choice ≠ 0), the character select |
| 8 | | only in World Circuit, Quick Play or Multiplayer (the race setup's mode, `0x535611`, 0–2): the character select |
| 9, 11 character select | | online (gp−0x1680 = 1): the character setup. **World Circuit: the race is set up as free ride** (kind 4, type 12), the event is the character save's last place (`+0x27C`, `0x146D98`), or event 14 when its `+0x000` says the career is new, gp−0x1F38 = 1, committed, gp−0x1714 = 1, and **the game starts**: `cPreGameLoadScreen` (`0x232658`). Quick Play: the character setup (player 0); Multiplayer: the character setup for the state's player |
| 12 character setup | 0 Continue | online: the online main menu; gp−0x171C and player 1: the multiplayer circuit; World Circuit or Quick Play: the event select (gp−0xB4C = 1, gp−0xB5C = gp−0xB58 = 0); Multiplayer: player 0 goes on to the character select for player 1, player 1 to the event select (or the circuit when gp−0x171C) |
| | 1 Equip | the outfit shop (`cFEStateCharEquip`, 0xAF0 bytes) |
| | 2 Rider | the rider details |
| | 3 Radio | the audio options (`cFEStateAudioOptions`) |
| 13 rider details | 5 | the rewards room (`0x1D4C10`, 1) |
| | 7 | the uber tricks |
| | 9 | the rider's bio |
| | other | the radio |
| 16 audio options | | the radio |
| 19 event select | | Multiplayer: the bragging rights (`cFEStateBraggingRights`, 0x73C bytes); else the rules (`cFEStateRuleSelect`) |
| 20, 21, 23 | | `cPreGameLoadScreen`: **the race starts** |
| 22 multiplayer select | | gp−0x171C = (choice ≠ 0) (the multiplayer circuit), the character select |
| 24 options | 28–32, 34, 36 | the options' screens (34 is the device select, id 33); 32 and 34 remember where they came from (`+0x0C` = 24 or 34) |
| 32, 37, 38 | 0, 1, 2 | the device select (0x23C bytes: `0x18D828(…, 2, 1)` for 0, `(…, 1, 0)` for 1, `(…, 2, 0)` for 2) |
| | other | the profile load (`0x18ECD8(…, choice >> 8, choice & 0xFF)`) |
| 39 lodge | 0 | free ride from the lodge: kind 4, type 12, the event the character's last place, committed, the game starts |
| | 1, 2 | the outfit shop (lodge flavours) |
| | 3, 4, 5, 6 | buy stats (`cFEStateBuyAttrib`), the lodge's rider details, the audio options, the title |
| 40 | 9, 10, 12, 13, 15 | the rewards room, the mountain room, the uber tricks, the career stats, the bio |
| 43, 44, 46 | | the peak room, the trophy room, the six reward galleries |
| 59 | | offline again, the character select |

**`fe_flow_back`** (`0x1A16F8`): 2 and 39 go to the title; 5, 11, 22 to the main menu; 8 to the main menu when the mode is 0–2, else by `+0x0C` (below); 9 to the online main menu online, else to the main menu (Multiplayer's second player back to the first player's character setup); 12 to the character select for the state's player; 13, 14, 16 to the character setup (or the lodge, in the lodge); 15, 18 to the rider details (or the lodge's); 17 to the audio options; 19 to the character setup (player 1's in Multiplayer); 20, 21 to the event select (gp−0xB58 = 1, gp−0xB5C = 0; from 20 its `+0x44` cleared); 23 to player 1's character select; 28–32, 36–38 to the options; 33: 1 starts the game, 2 online the SSX World state, 0 the options (when `+0x0C` is 34) or the save screen; 35 by `+0x0C`: 24 the save screen, 9 the character select, 39 the lodge; 40, 41 the lodge; 42 the lodge's rider details; 43 the character setup (or, in the lodge, its rider details); 44 the mountain room; 45 the peak room; 46 the rider details (or the lodge's); 47 the rewards room.

**The menu memory** (`FEFlowState`, gp+0x1E10: a count (86) and a byte per state id, `0x1A0680` allocates, `0x1A06E8` frees, `0x1A0728` reads, `0x1A0740` writes): `fe_state_start_restore_menu` (`0x186588`, the start of most states) puts the screen's `Menu` back on the item it was on last time; `fe_state_end_save_menu` (`0x186618`, their end) stores it.

## The title (`cFEStateTitle`, id 0)

`fe_title_setup` (`0x1947B0`) loads `06title`, plays its first thread, and asks for the front end's music screen 0 (`fe_music_screen`). Its transition in (`fe_title_transition_in`, `0x194830`) waits out a countdown (gp−0x1930: 300 in the image and never set again, so **only the first title after boot waits, 5 s**) before activating `Menu0000` and showing `tReal` (its drawn bit); the screen's thread has no 0x42, so this is what lets the title run; when `tReal` is made (`+0x94`, `0x1949C0`) its value is set to 0. **The attract loop** (`fe_title_update`, `0x1948E0`): a counter rises by one a tick and any button on either pad resets it; at 1,801 ticks (30 s) it resets and asks for the intro movie (bit 4), which the FEModule's tick plays. Select (`fe_title_event`, `0x194A18`) goes to `fe_flow_next` with the item's value and pushes its answer in place (`uistack_push_replace`); nothing else is handled. Its `+0xA4` (`0x194A80`) answers 0x101 to the choice (the item's thread and sound) and 0x100 to the rest. **The retail `06title` has one item, `tReal`** (in `Menu0000`), so the title's choice 1 (the debug front end) can't be made. Choosing it plays `tReal`'s event-2 thread (frame 5: 0x43, the state leaves; frame 39: 0x41, it closes).

## The main menu (`cFEStateMainMenu`, id 2)

`fe_mainmenu_setup` (`0x194AE0`): `07main_men`; the 32 bytes at `0x5302B8` cleared; every online subsystem shut (`0x266A00`, `0x260D30`, `0x25B3B0`, `0x256728`, `0x255370`) and the Network interface committed; the music screen 1; the pads present counted (`+0x55`, the input object's `+0x164`/`+0x16C` for pads 0 and 1), again each tick (`fe_mainmenu_update`, `0x194E08`). **What is greyed out** (`fe_mainmenu_predraw`, `0x194C28`; `fe_item_grey_out` `0x1944D0` disables the item and caps its alpha at 0.5): `3multi play` with fewer than two pads (and the cursor moved off it, to item 1), `5online` when the network isn't available (gp−0x704).

**The items' values** (`fe_mainmenu_object`, `0x194D50`, as each object is made): `1conquer` 11, `2quick play` 9, `3multi play` 22, `4bonus material` 5, `5online` 49. The predraw's Multiplayer: with two pads, while the state runs (phase 5), the item is enabled and passed over no more, at alpha 1 (its `+0xCC` with 0, `+0x44` with 0); the predraw doesn't move the cursor. Its `+0xA4` (`0x195320`): the choice 0x101 once `+0x48` is set (else 1, the sound alone), misc 0x100, the rest 0x101.

**Its choices** (`fe_mainmenu_event`, `0x194EE0`): select sets the race setup's mode by the item's value and commits it: 9 Quick Play (mode 1), 11 World Circuit (mode 0), 22 Multiplayer (mode 2), 49 Online (mode 2, and the online subsystems started: `0x255338`, `0x25B378`, `0x260CA8`, `0x2669C8`), 5 Bonus Material; then `fe_flow_next`. (A child popup `cFEPopupSelectMultiplayerMode`, vtable `0x469158`, is built for 22 only while `+0x48` is 0, which the code above has just made 1: it never shows.) Back goes to `fe_flow_back` (the title). Event 7 (`UIOption`, Square: the menu element sends 7 for action 0x7C and 8 for 0x7D) pushes the options over the menu (`cFEStateOptions`, phase 1). Event 8 (`UIMisc`, Circle) counts; at the seventh press, `2quick play`, `3multi play` and `4online` are enabled whatever the pads.

## Choosing a character (`cFEStateCharSelect`, id 9)

`fe_charselect_new` (`0x181100(…, player)`): `+0x44` the player, `+0x15` the pads not taken by the players before it. `fe_charselect_setup` (`0x1811B8`): `08sel_char`; **the camera** looks from (0, 200, 0)… at the origin with a field of view of 25° (0.4363 rad); the player's rider view shown. `fe_charselect_start` (`0x181378`) puts the cursor on the slot's current character and shows it. The items are named `0`–`9` (`fe_charselect_object`, `0x181690`): each gets its character's name (Char interface `0x14EEC8`) and its value the menu index; **the menu order** (`0x440B68`): Zoe, Moby, Psymon, Griff, Viggo, Elise, Nate, Mac, Allegra, Kaori. The title reads `kT_TITLEPlayer1SelectCharacter`/`…2…` in Multiplayer. Only the ten characters are offered here; the unlocked ones are worn through a character (*The rider details*).

**The items** (`fe_charselect_object`, `0x181690`): each of `0`–`9` gets its character's first name (Char interface `char_first_name`) and is **hidden** (drawn bit off); focus (event 1) shows it and focus lost (2) hides it again, so only the name under the cursor shows. `titlesel_character` is hidden in Multiplayer, `titlesel_character_multi` outside it; an object `names menu` (in no retail screen) would run across and wrap. The transition in (`fe_charselect_transition_in`, `0x181318`) shows the slot's stats when entering again and never says done (the screen's 0x42 does); the update (`0x181490`) runs the view (`fe_charselect_view_update`, `0x181F60`) then the input; the exit (`0x1812A8`) stops the view's preview outside World Circuit. Its `+0xA4` is the base's (0x101).

**Moving the cursor** (event 1) shows the character at once: the rider view changes, and the slot's pad, character and cheat character (`+0x4C`) are set and committed (NewPlayer: `0x1472C8`, `0x147448`, `0x1474A8`); **the stats panel** (`fe_charselect_show_stats`, `0x181C40`) shows the seven stats (Stats interface: `0x148BC8`, `0x148C68`, `0x148B78`, `0x148CB8`, `0x148D58`, `0x148D08`, `0x148C18`) as `NumAttr0`–`6`, each the stat × 0.2 (gp−0x5A1C) printed `%.1f` (gp−0x1D40; 5–55 → 1.0–11.0) and a bar out of 55 (the progress elements `0pb`–`6pb`: their `+0x80` maximum 55, `0x39BF78` the value), and `NumAttrOver` the sum less its remainder by 5, × 0.028571429 (gp−0x5A18, 1/35), with the `overall` bar at that ÷ 7. A new career's stats are all 5: every character shows 1.0 and an overall of 1.0. **Select** (5): the same, the rider view told to celebrate (`+0xC20` = 1), the player's pad mask set, and `fe_flow_next`. Back (6): `fe_flow_back`. 7: the options over it. 8: the profile load (`0x18ECD8(…, 2, 1 << pad)`) in its place, with the flow's `+0x0C` = 9. **The view** (`fe_charselect_input`, `0x1814C0`): `UICamRotate` (the right stick across) turns the rider (3° per unit a tick, kept in 0–360), `UICamZoom` (L1 − R1) zooms (`+0x58`, 0–1, −0.1 per unit), `UICamPan` (the right stick up and down) raises the view (`+0x5C`, −1–1, −0.1 per unit).

## The character setup (`cFEStateCharSetup`, id 12)

`fe_charsetup_setup` (`0x182998`): `09set_char`, the title `kT_TITLEPlayer1SetupCharacter`/`…2…` in Multiplayer, the slot's revert (the working copy reloaded), the rider view on the slot's character; the items `Option_Continue` 0, `Option_Equip` 1, `Option_Rider` 2, `Option_Radio` 3, and `Option_GBA` hidden and disabled. `fe_charsetup_show_rider` (`0x182E28`, from the setup) writes the slot's character's first name in `rider name`. The setup shows the four options (their drawn bit) and passes over `Option_GBA`. Select and back go to the flow (above), its answer pushed in place; 7 pushes the options. Each of the three stops the view's preview (`0x183240(…, 0)`). The update (`fe_charsetup_update`, `0x182CA8`) is the input, then `0x182F30` (the view); `+0xA4` (`0x182CD8`) answers misc 0x100, the rest 0x101.

## The rider details (`cFEStateRiderDetail`, id 13)

Built on the character setup (`0x182930`, then id 13, vtable `0x46C9D0`). `154rider_details`; the start (`fe_riderdetail_start`, `0x183440`) gives `Option_1`–`Option_5` the values 5–9. Select (`fe_riderdetail_event`, `0x183780`):
- 5: the rewards room; 7: the uber tricks; 9: the bio (through the flow).
- **6, the cheat character**: when the character owns any extra character (`0x157810` > 0), the cheat character select opens over it as a child.
- **8, the rider's nickname**: the keyboard popup (`cKeyboardPopup`, 0x444 bytes, `0x1CB078`): 15 characters at most, key 0x4B enabled and keys 0x0E, 0x27, 0x28, 0x34, 0x1A, 0x19, 0x35, 0x40, 0x41, 0x42 disabled, starting from the slot's name (`0x147170`).
- When a child closes (`fe_riderdetail_child_news`, `0x183668`): from the cheat character select, if confirmed, the slot's cheat character is set and committed; from the keyboard, if accepted and not empty, the slot's name (`0x147138`) is.

**The cheat character select** (`cFEStateCheatCharSelect`, id 10, 0x1E4 bytes, `fe_cheatchar_new` `0x182290(…, player, character)`): a row of pictures: first the character's own face (`mobyface`… by character, `0x440B78`), then each extra character of the rewards file's table 8 ([docs/formats/rewards.md](../formats/rewards.md)) that this character owns (`0x157F50`), with its picture, its name and its id (the record's byte `+0x0F`). Focus shows the name; select (`fe_cheatchar_event`, `0x182700`) puts that id (0 for the character's own) in the slot's `+0x4C`, commits and closes; back closes with none. **So an unlocked character is worn by one of the ten**: the slot keeps the character (its stats, money and save) and the cheat character replaces the model.

## The uber tricks (`cFEStateUberTrick`, id 18)

`66ut_btnmap`: two menus, the button slots (`+0x4C`) and the tricks for the chosen slot (`+0x50`), over the BAGT interface (id 6): `0x150000(profile, slot)` the slot's tricks (8 bytes each: the anim id, the trick id at `+0x04`, **the price** at `+0x06`), `0x1500B8` owned, `0x150028` for sale, `0x14FDF0` assign. On a trick (`fe_ubertrick_event`, `0x1852D8`):
- **focus**: the help reads `kT_66HELPCustomUber` when owned; outside World Circuit `kT_FEHELPTrickBuyCTM` (tricks are bought in the career only); for sale, `kT_OVRCMNSaveCashUber` when the character's money is below the price, else `kT_FEHELPTrickAvailBuy`; the price and money shown (`0x184590`).
- **select**: an owned trick is assigned to the slot and committed; one for sale, in World Circuit, with enough money, opens the buy popup (`UITRICKBUY`, 0x70 bytes, `0x1CABF0`, with the trick's name, `0x116938`, its price and the money); otherwise the refusal sound (4). When the popup closes confirmed (`fe_ubertrick_child_news`, `0x184FB0`), the price is spent (`econ_spend`), the trick marked owned (BAGT `0x14FE78`) and committed, and the help says it is owned.
- **7**: the rider view plays the trick's anim (`anim_play_id`), a preview.
- back from the tricks returns to the slots; from the slots, `fe_flow_back` (the rider details).

## The options (`cFEStateOptions`, id 24)

`0x188810(…, clear)`: `18options`; with `clear`, the menu memory for 24 is cleared (the states that push it over themselves, event 7, pass 1). Select (`0x1889F0`):
- **`6`: the cheat codes**: the keyboard popup with an empty text; when it returns (event 0xD), the text is checked (`fe_cheat_code`, below): the accepted sound (6) or the refusal (4).
- `8` (and back): when any options screen changed something (the four flags gp−0x1C20…−0x1C14) and the question wasn't asked yet (gp−0x1C10), **"save the options?"** (`cFEPopupOptionReset`, vtable `0x46B010`, screen `111resetopts`, `kT_FESaveOptionsQuesPS2`; `0x188EC8` clears the flags); yes goes to the save screen (the flow, `+0x0C` = 24), no leaves. Else the state plays `TransitionOut` and is destroyed when closed (it was pushed over another state).
- the other items: `fe_flow_next` with their value.

### The cheat codes (`fe_cheat_code`, `0x187DA8`)

The text is copied, passed through `0x2C2590` (case folding: the codes match in lower case), hashed (`name_hash`) and compared with 26 hashes. **They change profile 0 only, for all ten characters.** The codes found by hashing candidates (lower case):

| Code | Hash | Gives |
|---|---|---|
| `zenmaster` | `0x0539AB42` | extra character 10 (Brodi) |
| `worm` | `0x0007E68D` | 11 (Eddie) |
| `bronco` | `0x0699649F` | 13 (Luther) |
| `back2future` | `0x080C4F45` | 15 (Marty) |
| `slicksuit` | `0x0FA26044` | 17 (Hiro) |
| `brokenleg` | `0x061C8197` | 18 (Jurgen) |
| `notsosvelte` | `0x064694E5` | 19 (Svelte Luther) |
| `windmilldunk` | `0x03F22E2B` | 20 (Stretch) |
| `milkemdaisy` | `0x0CD28689` | 21 (Cudmore) |
| `wheresyourtail` | `0x0B582D1C` | 22 (Bunny San) |
| `tankengine` | `0x01CB90E5` | 23 (Churchill) |
| `boneyardreject` | `0x0715E0E4` | 24 (Gutless) |
| `betyouveneverseen` | `0x00F3223E` | 25 (Snowballs) |
| `callhimgeorge` | `0x00DE3475` | 26 (NW Legend) |
| — | `0x0EAFC69E` | 27 (Unknown Rider) |
| `greatwhitenorth` | `0x0DD36D88` | 28 (Canhuck) |
| — | `0x082DE683` | `econ_set_flag(…, 1, 1)`: the peak 2 pass |
| `biggerthank7` | `0x04B1FF67` | flags 1 and 2: both peak passes |
| — | `0x061F9F02` | every item of the kind counted by `0x1573C0`, each (`0x1585C8`), and its mask (`0x1588B8`) |
| `postnobills` | `0x05B65653` | every poster (`reward_grant_poster`) |
| `gotitgotitneedit` | `0x0A0CF7C4` | every card |
| `naturalconcept` | `0x0B5D8914` | every piece of art |
| — | `0x0717257D` | every item of the kind granted by `0x1584E0` (count `0x1573A0`; the videos, by elimination) |
| `nogluerequired` | `0x074F6CF4` | every figure |
| — | `0x0BCF3974` | every outfit item of type 1, 2 or 3 that `0x14D908` allows, in all three banks |
| `shoppingspree` | `0x070694D5` | every outfit item of type 1, in all three banks |

Characters 10–28 are unlocked with `reward_unlock_character(…, 0, rider, character, 0)`; there is no code for JP (12), Marisol (14), Seeiah (16) or Far East Myth (29).

## The options' screens

Each is a plain state over `uistate_new`; back commits the Option interface (id 4) and returns through the flow; event 7 opens the reset question (`cFEPopupOptionReset`, the same yes/no popup); each change sets its screen's *changed* flag (gp−0x1C20 game, −0x1C1C sound, −0x1C18 HUD, −0x1C14 controller), which the options menu asks about when left. All live in **the options word** (`0x535010`, [backend.md](backend.md)) unless said.

- **Game** (`cFEStateOptionsGame`, id 28, `19game_opt`; `fe_optgame_setup` `0x188F98`, `fe_optgame_event` `0x1899B8`): three list rows: **language** (bits 22–24: American, French, German, Spanish), **speed units** (bit 19: MPH, KPH), **widescreen** (bits 20–21: off, 16:9, anamorphic). A change applies at once: the screen mode (`0x228C50` on the game manager); a new language also reloads the strings (the game manager's `+0x8C`, its `+0x1C` with the language), redraws the screen and switches the speech (`speech_set_language`). Items `6` and `7` open the screen position (`cFEPopupScreenPos`, vtable `0x46AE70`) and the video calibration (`cFEPopupVideoCalibration`, vtable `0x46AF40`, id 27) popups. Back also reloads the strings.
- **Sound** (`cFEStateOptionsSound`, id 29, `141advsettings`; `fe_optsound_event` `0x18A908`): `1lb` the speakers (bits 12–13; labels stereo, surround, mono, DTS; applied by `0x18BF30`), `2sl` music (bits 0–3), `3sl` effects (bits 8–11), `4sl` speech (bits 4–7), the sliders 0–11 ([sound.md](sound.md), *The options*), `5lb` the DJ (bit 17), `6lb` arcade (bit 16), and online only `7lb` (bit 18). Each slider and switch is applied to the sound object as it changes (`options_set_music_volume`, `…_sfx_…`, `…_speech_…`, `options_set_dj`, `options_set_arcade`), and all five again on leaving.
- **HUD** (`cFEStateOptionsHUD`, id 30, `21hud_opt`; `fe_opthud_event` `0x18C2D8`): three items `1`–`3`; **moving the cursor onto one sets the HUD option** (bits 30–31) to its value, no select needed ([ui.md](ui.md), *The HUD option*).
- **Controller** (`cFEStateOptionsController`, id 31, `22control`; `fe_optcontrol_event` `0x18CA48`): per player, in the slot (NewPlayer, id 1): `1lb`/`2lb` vibration for players 1 and 2 (`0x147528`); switching it on gives a test rumble (`fe_pad_rumble(10, 10, player)`) for 60 ticks (`fe_optcontrol_update`, `0x18D090`, stops it); `3lb`/`4lb` the control layout (`0x147658`; `0x18CF88` shows `default text` or `pro text`). **The rumble** (`fe_pad_rumble`, `0x18D140(a, b, player)`, 11 callers) drives a DualShock (type 2) only: with s = max(0, 0.91333·a − 18.5185) and b' = 0.99167·b, the small motor gets max((s − 2)/972.22, (b' − 0.5)·0.01) and the large max((s − 100)/5000, (b' − 70)·0.00625), each at least 0.
- **Save and load** (`cFEStateOptionsSaveLoad`, id 32, `25saveload`; `fe_saveload_event` `0x18D680`): `1saveoptions` (0), `2loadoptions` (2), `3loadreplay` (1), `4new game` (3, behind the confirmation `kT_HELPCreateNewFilePrompt`, `cFEPopupConfirm`, 0xBFC bytes, `0x1D9A10`), and `2`, `3` (0x200, 0x300, the choice then carrying the player's pad bit); in the lodge, load replay and new game are greyed out (`fe_saveload_predraw`, `0x18D3F8`). The flow turns them into the device select (save 2/1, load 2/0, replay 1/0) or the profile load.
- **Device select** (`cFEStateOptionsDeviceSelect`, id 33, 0x23C bytes, `120MCselect`, `0x18D828(…, kind, save, 0)`; loading clears the memory card manager's `+0x11C`): the memory card slots with their free space (`Memory card text`, `1percentage`, `%dmemory card`), on the memory card states' base (`0x1D53F8`; its methods `0x1D5900`… are in the second half). Its own methods: setup `0x18D8A0`, `0x18DED8`, `0x18DE08`, the card's text `0x18E548`, the button texts `0x18E1B0`–`0x18E4B0`.
- **Credits** (`cFEOptionsCredits`, id 36, `26credits`): a scrolling text (`TextScroll`, `kT_CREDITS…`) with pictures (`Bitmap0000`); setup `0x185B08`, start `0x185C10`, draw `0x185FB0`, input `0x186458`.

### Profiles and the memory card

**The profile load** (`cFEStateProfileLoad`, 0x280 bytes, id 35, `93profile_load`; `fe_profileload_new` `0x18ECD8(…, kind, pads)`; the memory card states' base `0x1D53F8`): the kind goes to gp−0x1B08 (1 save, 2 load, 3 new); the player is the slot whose pad is in the mask. Select (`fe_profileload_event`, `0x18FDC8`), once the memory card manager (the game manager's `MCManager`, `0x227FC8`) is ready (`+0x214` = 3): loading a file asks the manager to load it (`0x23C7C8(…, 1)`); saving or a new profile first asks for **the profile's name** on the keyboard popup (`Keyboard`, `kT_KEYUserName`, the same keys as the nickname), starting from the slot's name. When the name returns (event 0xD), an empty one becomes `kT_MEMPlayerName` with the slot's number (`PLAYER %d`…), it is stored in the slot (`0x147138`) and in the manager's save name (`+0x276`, UTF-16), committed, and the save goes on (`0x18FCD0`). Back cancels the card operation; 7 deletes the chosen file (not when loading). When done (`fe_profileload_finish`, `0x18FB28`) it goes by `+0x27C`: 0 back through the flow, **1 straight into free ride** (kind 4, type 12, the character's last place: the game starts), 2 the title. The file list and the card's state are drawn by `0x18F2F0` (`player%d`, `pan.loc`), the button help by `0x18EFA8`–`0x18F1A0` and the titles by `0x1902F8`–`0x1907A0` (`Title_SaveProfile`, `Title_LoadProfile`, `kT_FEProfileNew`, `kT_HELPCreateSaveNewFile`).

**At start-up** (`cFEStateMemCard`, `0x186A78`, built by the front end's load mode, `FELoad`, `0x232A60`; screen `06cAutoload`): the memory card check before the title, on the same base: its update (`0x186C60`) runs the card states' update and, once the manager is idle, hides the animation; the messages (`0x187718`: shown for the manager's states 2, 3, 6, 0x1F–0x22, 0x31–0x36) for no card (`kT_MEMFENotDetectedStartUpPS2`, yes to go on without saving, `kT_MEMOVRetry`), an unformatted card (`kT_MEMOVNotFormattedPS2`) and no space (`kT_MEMNoSpaceStartPS2`); `0x187820`/`0x187990` find the save files (`%s-%s*`).

**Never built**: three states have constructors no code calls: `122bAutosave` (`0x187C88`, vtable `0x46B0E0`), the profile select `05sel_prof` (`0x18EAD0`, id 8) and the multiplayer select `86sel_multi` (`0x1A3088`, id 22); the flow still has their ids.

## The audio options and the radio

**The audio options** (`cFEStateAudioOptions`, id 16, 0x80 bytes, `fe_audioopt_new` `0x196028(…, player, may_edit)`; `140audio`, or `142audio_pda` when opened from the pause menu, the GameModule being the game manager's `+0x84`): five items (`fe_audioopt_object`, `0x196578`): `radio big` 0, `request line` 1, `big mountain` 2, `playlist` 3, `edit req` 4, with check boxes `0box`–`3box` on the current one. It reads the character's radio mode (Reward `0x158770`) and whether it has a playlist (`0x158828` > 0, `+0x7C`). Select (`fe_audioopt_event`, `0x196718`): 0 and 2 always, 1 and 3 only with a playlist, become **the radio mode** (stored for the character, `0x158868`, and applied, `music_set_radio_mode`: 0 EA Radio Big with the DJ, 1 the playlist with the DJ, 2 Big Mountain Audio (ambient), 3 the playlist without; [sound.md](sound.md)). 4 opens the radio when editing is allowed (`+0x74`: from the lodge) or a playlist exists. The help: `kT_HELPAUDIORadioBig`, `kT_HELPAUDIOBMA`; for the playlist modes `kT_FEHELPCustPlayDJ`/`…NoDJ` with a playlist, else `kT_HELPAUDIOCreateInLodge` (in a race), `kT_HELPAUDIOCreate` (editable) or `kT_HELPAUDIOCreateInCTM`; `kT_HELPAUDIOEditReq`. Back stores and applies the mode, then closes (in a race) or goes back through the flow.

**The radio** (`cFEStateRequestLine`, id 17, 0x210 bytes, `fe_radio_new` `0x196BC8(…, player, may_buy)`; `16radio`, or `143radio_pda` in a race, where it also hides the HUD: message 3 to the `hud` state). Two 64-bit masks per character from the Reward interface: **the playlist** (`+0x158`, `0x1587C0`) and **the songs owned** (`+0x160`, `0x158798`); the money (`+0x168`), the song list (`+0x4C`, count `+0x14C`, from the sound object's `+0x504`). Focus shows the song's title and artist (`kT_OVRCMNSongBy`), its price and the buttons (`kT_BTNRemSong`, `kT_BTNAddSong`, `kT_16BuyMusicTracks`). Select (`fe_radio_event`, `0x197538`):
- **an owned song toggles in the playlist; the last song can't be taken out** (the list never becomes empty);
- **a song not owned** can be bought only when buying is allowed: **the first six songs are free** (the popup says how many free ones remain, `kT_OVRCMNFree`), after that **each costs 5,000** (`fe_radio_song_price`, `0x198B20`), and with less money the popup doesn't open. The popup (`cUIStateBuyPopup`, 0x70 bytes, `fe_radio_open_buy` `0x1989C0`) confirms; then (`fe_radio_child_news`, `0x197A10`) `fe_radio_buy_song` (`0x198910`) has the Reward interface record and charge it (`0x1585C8(…, song, pay = more than five owned)`, returning the money left) and adds the song to both masks.
- Back stores both masks (`0x1588B8`, `0x158890`), sets the custom playlist (`music_set_custom_playlist`), and returns to the audio options (or closes, in a race).

**Money on screen** (`fe_format_money`, `0x198B28`, 24 callers, here and in the overlays) writes a sum into a static buffer (`0x4C5D10`) by the language: American `$ 12,345`, French `12 345 $`, German `$ 12.345`, Spanish `12 345 $`; a minus sign first when negative; digits grouped by three.

## The outfit shop (`cFEStateCharEquip`, id 14)

0xAF0 bytes (`fe_charequip_new`, `0x198DF0(…, player, buy, lodge)`: the character setup passes (player, 0, 0), the lodge (0, 0, 1) to equip and (0, 1, 1) to buy), `12equ_char`; two flavours, **buy** (`+0xC8` = 1, the lodge's *Buy Gear*, `kT_CMNBuyGear`) and **equip** (`kT_CMNEquipGear`). It keeps the character, the money (`econ_money`, `+0xC0`), the outfit's equip points in use (Bolt `0x14B478`, `+0xC4`) and, in the lodge or when buying, the peak (from the character's last place: events 17, 18 → 1; 19, 20 → 2; 21 → 3). The items are a tree (the Bolt tables, [rider.md](rider.md)): a folder (item flag 0x20) opens its contents (a stack of depth `+0x120`); the board folder (gp−0x1F10) switches the view's mode (`+0xAE0` 3, and 4 coming out). On an item (flag 4), select (`fe_charequip_event`, `0x199C60`):
- **buy**: the price is the item's `+0x0E` × 10 when positive; with the money enough, the buy popup (`0x19C820`); confirmed (`fe_charequip_child_news`, `0x1998A8`), `fe_charequip_buy` (`0x19BEB8`) buys it through `bolt_unlock(…, item, 1)` (which spends the price, [backend.md](backend.md)) and keeps the money left, and the lists are refreshed;
- **equip**: allowed when **the equip points in use plus the item's stay within 3,392** (gp−0x1818); it is put on (`0x19BF20`), the points recounted and the view refreshed.

The help (`fe_charequip_help`, `0x19A7D0`): an empty folder says `kT_HELPBoughtMaxItems` (buying), `kT_HELPNoItemsCTM` or `kT_HELPBuyItemInCTM`; a folder `kT_FEHELPChooseCatContinue`; buying, `kT_129HELPSaveCashItem` below the price else `kT_FEHELPItemAvailBuy`; equipping, `kT_FEHELPRemoveItems` over the points else `kT_FEYourCurrentOutfit`. Back climbs the tree, and from the top leaves through the flow (the view told to stop celebrating). Its helpers (`0x19A0D0`–`0x19C970`) fill the lists, the categories (`kT_FECategories`, `kT_FEEmpty`), the points bar (`equip points`, `barandpoints`), the preview and the price texts.

**Equipping in detail** (read 2026-10-11; ported in `ssx3_hud::charequip`, the character setup's Equip Gear). **The new** (`fe_charequip_new`): the slot's character (`newplayer_slot_character`), `+0x958` (count) 0, the folder stack `+0xD0` (0x50 bytes) all the top (gp−0x1F20 = −1), depth `+0x120` 0, the six rows' changes `+0xA78` −99,999 (`0xFFFE7961`), the textures `dollargreen`, `dollarred`, `checkbox` (`+0xA98`) and `empty box` (`+0xA9C`), `+0xAA0` (a folder's box) 0; the money; **`outfit_commit`** on the record, then `outfit_points`; the peak −1 outside the lodge and the buy; the top folder's items (`fe_charequip_fill`); the icons' archive asked for (`0x19DA48` with the Bolt's name for the character, `0x14B700`). **The items of a folder** (`fe_charequip_fill` `0x19B1B8`): `bolt_items_in_folder(…, folder, out, −1, 0)` ([rider.md](rider.md)); those with a name and flag 4 or 0x20; equipping, an item when the record's state has 0x02 (owned), a folder when `fe_charequip_folder_owned` (`0x19B008`: through its folders, an item with flag 4, owned, not a folder); buying, an item not owned and of the peak (`+2`) when there is one, a folder by `0x19B0D0`; `qsort` by the i16 at `+0x0A` (`0x198DD8`). **The objects** (`0x199490`, `+0x94`): `title equip character` `kT_CMNEquipGear` (buying `kT_CMNBuyGear`); `helptext` hidden; `btext5` the other flavour's title in the lodge, else hidden; `ps2sq`, `xby`, `ngcy` hidden outside the lodge; `heading` the top's (`0x19BC18`: `kT_FECategories` at the top, else the folder's name as a string key); `MnuGroups` the menu, over the count; `buytotals` hidden equipping; `1right` the money (`fe_format_money`); `2right` and `points` emptied; `bolt01` kept; `barandpoints`, `overbar`, `overbar2`, `equip btm left`, `largeshape` hidden; the rows `1`–`6` (`0x440E18`, their value the row) and the boxes `check1`–`check6` (`0x440E30`) filled (`fe_charequip_row`) when within the count, else hidden. **The setup** (`0x199278`): `12equ_char` with thread 0; the view's anim 0x1B2, `+0xAA4`/`+0xAAC` 0, `+0xAA8` −1; the camera (`0x19C020`); the music's screen 2. **The start** (`0x1993D8`): equipping `0x19A270` (the title, `buytotals` and `largeshape` hidden, `equip btm left` shown, the view on, `+0xAE0` 1); `overbar` (`0x19BCC8`: shown, its scale (1, −f, 1), f the points in use from 1,500 over 3,392 − 1,500, not below 0) and `overbar2` at 0 (`0x19BD80(change)`: f with the change, 0–1, its colour `0x4C60E8` (1, 0.2, 0.1176, 0.1176) over the limit else `0x4C60F8` (1, 0.8627, 0.3412, 0), as `fe2_static_init` sets them); the rows from the first, selected (`fe_charequip_rows(…, 1, 1)`); `fe_state_start_restore_menu`. **The rows** (`fe_charequip_rows` `0x19B650(reset, select)`): the six rows and boxes hidden; with `reset` `ui_menu_set_count` (the count, at least 1); the rows from the menu's first (`0x19B550` equipping); none: row `1` shown in `0x4C6108` (white) with `kT_FEEmpty`, the menu's count 1 and first 0; the same row selected again (clamped), the first with `reset`. **A row** (`fe_charequip_row` `0x19B818`): the item at first + row; a folder its name as a key and `+0xAA0` for its box (0: hidden); an item its name as written, and the states copied, `outfit_points`, `outfit_equip(…, item, state bit 0x04 clear)`, the points again: the change kept in `+0xA78`[row], the box `checkbox` with 0x04 set else `empty box`; the states put back (`0x14ACB0`). **Focus** (event 1; `0x19A9F0`, equipping `0x19AA40`): `barandpoints`, `bolt01`, `points` hidden; on an item with flag 4 (not a folder) `barandpoints` shown, `bolt01` its icon once the archive is in (`+0xA60`, `0x19A0D0`), `overbar2` at its change (else 0); then the help. **Chosen** (event 5, `fe_charequip_event`): a folder one deeper (`+0x120`), the heading, the stack, its items, the rows (1, 1), the boards folder (gp−0x1F10 = 3) the view's mode 3; an item with flag 4, equipping, when its change plus the points in use stay within the limit and **`fe_charequip_toggle`** (`0x19BF20`: the selected item, flag 4, `outfit_equip(…, item, its state's 0x04 clear)` then `outfit_commit`) did: the points counted, the rows (0, 1), the bars, the view dressed again (`0x19ACD8`). **Back** (event 6): at the top, the view stops celebrating and the flow's back; else the board folder's mode 4, the heading, items and rows of the folder above; the depth goes down in **the menu's questions** (`0x199F58`, `+0xA4`): 1 (may it stop) the first always, any with the list empty, else those within it; 2 and 3 (scrolled) `fe_charequip_rows(0, 0)`, 1; 6 (chosen) a folder 0x101, an item that would go over the limit (or a row past the list) 0x110, else 0x101 (buying, by the price against the money); 7 (back) the depth less one and 1 when in a folder, else 0x101; 8 the lodge's `0x19A408`, else 0x100; 9 0x100; the rest 0x101. **The update** (`0x199970`): the input; the icons' archive in once (`+0xA60`, then the focus again); `loading text` shown while the view's model isn't in (`+0xCC8`); `0x19A670` (buying); the camera. The end (`0x199458`) turns the view off.

## Before a race: the event, the rules, the bets

- **The event select** (`cFEStateEventSelect`, id 19, 0x33C bytes, vtable `0x46B968`; read 2026-10-10 for the front end's map and ported, `ssx3_hud::eventselect`). The state passes nearly everything to **the map object** at `+0x48` (0x2F4 bytes, the overlays' code at `0x200700`–`0x2084E0`, area ui-screens2; the pause menu's transport, overlay 33, builds the same object). Its vtable: `+0x24` setup `fe_eventselect_setup` (`0x1866C8`), `+0x2C` exit `0x1867E8` (`0x200B38`: the async slot given back, `0x20D1D8` in modes 1, 3, 4, `music_overlay_stop`), `+0x34` start `0x1867B8` (`uistate_start`, then `0x200B08`: `0x2030E8` on the level, `music_overlay_start`), `+0x3C` transition in `0x186798` (`0x200AB8`), `+0x44` input `0x1869E8` (`0x2027B0`: 0), `+0x4C` after input `0x186A08` (`0x2027B8`, then the base `0x39E058`), `+0x5C` end `fe_state_end_save_menu` (no `Menu`, so nothing), `+0x64` update `0x186A48` (`uistate_input`, then `0x202870`), `+0x94` an object made `0x186778` (`0x200A18`), `+0x9C` events `fe_eventselect_event` (`0x186818`), `+0xA4` the menus' question `0x1869C0` (`0x202780`: chosen (6), misc (8) and 9 answer 0, neither thread nor sound, since the map plays its own sounds; the rest 0x101).
  - **The globals** (`0x4A1F14`–`0x4A1F24`): gp−0xB5C **the map's mode** (0 the front end's map, set by the setup itself; 1–4 the pause menu's transport, `ov_pause_event`), gp−0xB58 come back to (the flow sets it on the rules' back), gp−0xB54 **the level** (0 the peaks, 1 a peak's modes, 2 a mode's events), gp−0xB50 the mode chosen (0 race, 1 freestyle, 2 free ride, 3 earnings), gp−0xB4C the peak chosen (0–2; the flow sets 1 from the character setup, `0x200700` the race's event's peak in modes 2 and up).
  - **The object's fields**: `+0x00` the info page (Square in modes 2 and up; `0x203D00` sets it and `maptab text` to `kT_BTNShowInfo` or `kT_BTNShowMap`), `+0x04`–`+0x0C` each peak open, `+0x10`–`+0x1C` each mode open, `+0x20` + peak × 0x60 + mode × 0x20 + item × 4 each event open, `+0x140` (same layout) each event's medal (`0x200B98`, for the other modes' boxes), `+0x260` (`[0x98]`) the entry the confirm popup is about, `+0x2CC` the confirm popup up, `+0x2D0` its No hidden, `+0x2D4` the picture asked for (1 the mountain, 2 + peak), `+0x2D8` its async slot, `+0x2DC` the picture loaded, `+0x2E0` its fade, `+0x2E4` `MapPic`, `+0x2E8` the `Map` screen, `+0x2EC` the state, `+0x2F0` done.
  - **The entries** (0x6C bytes; `0x2003D0(peak, item, mode)` copies one, any other mode the first race): `+0x00` the event, `+0x04` the kind, `+0x08` the event type, `+0x0C` **left out of the front end's map**, `+0x10` named by its event (`0x144C60`: the event record's name), `+0x14` a name of its own, `+0x32` its help's string key, `+0x55` the path drawn for it on the peak's picture. Three tables: the races `0x477E10` (4 per peak, stride 0x1B0), freestyle `0x478320` (5, 0x21C), free ride `0x478978` (8, 0x360). Per peak: races Snow Jam and Metro-City; Ruthless Ridge and Intimidator; Gravitude; then the peak's back country rival time challenge (kind 5, type 4: Happiness, Ruthless, The Throne), its time challenge (type 6–8, left out) and on peak 3 a `DONOTUSE` (event 23, left out). Freestyle: the peak's slope style (kind 1, type 1), big air (kind 2, type 3), half pipe (kind 3, type 2), its rival points challenge (kind 6, type 5, named `Happiness Jam`, `Ruthless Jam`, `Throne Jam`) and its points challenge (types 9–11, left out). Free ride (kind 4, type 12): the peak's courses and its stations (left out), peak 3 two `DONOTUSE`.
  - **The setup** (`fe_eventselect_setup`): `Map` (into `+0x40`) and `femap_template`, each with its thread 0; gp−0xB5C = 0; then the object's setup **`0x200748(map, Map, state)`**: modes 1, 3, 4 call `0x20D158`; the level cleared unless the mode is 0 and gp−0xB58 set (so the rules' back comes back to the events); `0x203D00(0)`; `+0x2CC` 0, `+0x2D0` −1, `+0x2D4` 0, `+0x2D8` an async slot (`0x1A3C28`); `MapPic` hidden; `+0x2F0` 0; **the peaks** (`0x201798`: peak 1 open; peaks 2 and 3 shut when the career has them shut, `player_peak_locked` (`0x146008`), in Multiplayer (`0x535611` = 2) only when both players' careers do (`career_peak_locked`), so **a new career offers peak 1 only**); **the modes** (`0x201768`: race and freestyle open, free ride only in modes 2 and up, earnings shut); `0x202B20`, `0x2039D8`, `0x203AA0`; in modes 2 and up `0x203D88`, `feart` hidden and `title_title` shown; else `femaptab back` and `maptab` hidden, and `pdaart` (mode 0) or `pdatitle`, `pdabuttons`, `locktab1`, `locktab2`; mode 4 also `pdabtext2`, `pdaps2tri`, `pdaxbb`, `pdangcb`; and always `PEAKno`, `pdaPEAKno back`, `fePEAKno back`, `SP_GameInfo`, `HelpText`, the three peak outlines, `P1`–`P3you are here`, `SP_InfoDataTitle`. As `Map`'s objects are made, `0x200A18` puts `SP_PeakList` on item 2 (Peak 1: the list is Peak 3, Peak 2, Peak 1, Mountain), or 2 − the race's peak in modes 2 and up.
  - **Entering** (`0x200AB8`, with the state's bit 4, so once each time it comes on): `0x2030E8` on the level, the lists filled (`0x200E30`), the event's details (`0x207478`), `0x203D00` with `+0x00`. **Starting**: `uistate_start` (every element under the root activated), then `0x2030E8` again, which leaves only the level's menu active.
  - **Showing a level** (`0x2030E8(map, level)`): `0x203D00(0)`; the level set; the 14 menus (`SP_PeakList`, `SPG_Peak1`–`3Goals`, `Peak1`–`3Race`/`Freestyle`/`FreerideLocations`, `ConfirmMenu`) deactivated and hidden; with the popup up, `Locks` hidden and `ConfirmMenu` shown and active (its No hidden and passed over when `+0x2D0`); else level 0: `0x203D88`, `SP_PeakList` made to run down, active and shown, `title_title` `kT_240SelectPeak`; level 1: `0x2050E0`, the peak's goals menu likewise, `kT_FEHelpSelectMode`; level 2: the peak's mode's locations menu likewise, `kT_240SelectEvent` (the titles only in modes 0 and 1).
  - **Filling the lists** (`0x200E30`): `Peak3`, `Peak2`, `Peak1`, `Mountain` get the values 2, 1, 0, 3 and their colour (`0x208480`, below); each peak's `Peak<n>RaceGoal`, `FreestyleGoal`, `FreerideGoal`, `EarningsGoal` the values 0–3, coloured, and in modes 0 and 1 the last two passed over and hidden; every entry of every peak and mode: an entry left out (`+0x0C`) in modes 0 and 1 is shut, hidden and passed over, else open unless `0x200D48` says shut (only in modes 2 and up: a free ride (type 4) or a challenge's goal by `0x1464D0`, types 6–11 by `0x146A70`); the item `Peak<n><Mode>Loc<i>`: an event 23 passed over, else coloured; its text the event's name when named, else its own name, else for type 4 `%S` of the event's name, else `0x1FD1D8(type, name)` (a challenge's); its value the item's index. For races and freestyle `0x200B98` fills `+0x140`. `ConfirmMenu_Yes` and `_No` get 0 and 1. **So the front end's map offers**, on a new career, peak 1 only: Race (Snow Jam, Metro-City, Happiness's rival time challenge) and Freestyle (R&B, Crow's Nest, The Junction, Happiness Jam); every one open.
  - **The colours** (`0x208420` focused, `0x208480` not; the element's `+0x5C` with `0x4C8528`/`0x4C8538` and `0x4C8548`/`0x4C8558`, bss set by the module's static constructor `0x212830`, as the pause menu's): focused (1, 1, 1, 1) white, else (1, 0, 0, 0) black, open or shut alike.
  - **The peak list's details** (`0x203D88`, levels 0): `SP_PeakList Art`, `phl`, `Locks` shown (hidden under the popup); `peaklistcheck0`, `peaklist emptybox0`, `lock0` hidden; `peaklist check1`–`3` shown when the peak's four reward paths are done (`reward_path_done`); in modes 0 and 1 `Mountain` passed over and hidden; `PEAKno` and its backs hidden; for peaks 1–3, at level 0 a shut peak shows its `lock<n>` and hides its `peaklist emptybox<n>`, else `lock<n>` hidden (and in modes 0 and 1 the empty box too); `HelpText` hidden; then with the list's focused item (`+0xA0`; none before the menu is first active): Mountain (modes 2 and up) the mountain's page (medals, goals, money, a percentage), else `SP_GameInfo` hidden, `HelpText` shown with `kT_FEChoosePeakSelMode` (open), `kT_10HELPUnlockPeak2` (peak 2 shut) or `kT_10HELPUnlockPeak3`; modes 2 and up add the peak's goals.
  - **A peak's details** (`0x2050E0`): in modes 0 and 1 `peakgoal emptybox3`–`0` hidden; `PEAKno` shown with `fePEAKno back` (mode 0) or `pdaPEAKno back`, and `kT_Peak1name`–`3name`; at level 1 the peak's paths lit by the mode in focus (`peak<n>racegroup`, `fsgroup`, `freeridegroup`, `0x2066D8`); `peakgoal check3`–`0` hidden; in modes 0 and 1 `HelpText` `kT_FEChooseModeSelEvent`, and that is all; modes 2 and up fill the goals' page (each event's medal `[%s]` from `0x205038`, `kT_CMNNumComplete`, the money).
  - **The event's details** (`0x207478`): at level 2 `HelpText` shown; `Peak Locations Art` and `ehl` shown (hidden under the popup); at level 2 `PEAKno` and its back shown; the entry in focus (the selected item of the peak's mode's locations menu); `SE_box0`–`7` and `SE_check0`–`7` hidden (shown with the medals in modes 2 and up); `SE_Run` the event's name; the stations (events 17–21) take type 12 and at level 2 `kT_CMNHELPStations`; else with no help key a rival challenge's help (`kT_HELPChalAvail` open, `kT_HELPLockCompRace`/`Free` shut; types 6–11 shut `kT_HELPLockCompEvent` with the name), else at level 2 the entry's help key (`kT_HELPARA1`…); a free ride entry's type is its event's (`newrace_type_of_event`); then the jump table `0x471400` by type gives `SE_Event` and `PEAKno` the caption: 0 `kT_cmnRaceCaps`, 1 `kT_cmnSlopeCaps`, 2 `kT_CMNSuperpipe`, 3 `kT_cmnBigAirCaps`, 12 `kT_CMNStateFreeRide`; 4, 5 `kT_TITLERivalChallenge`, 6–8 `kT_MAPChal10`, 9–11 `kT_MAPChal9` with `PEAKno` the raw text `Rival`. At level 2 the entry's path lit (`0x2066D8`). Then free ride: `SE_Data1Label` `kT_MAPCollectibles` with the found count (`0x153590`/`0x1533C0`), `SE_Data2Label` `kT_MAPBigChallenges` (`0x154350`/`0x154310`; none `-`); else `SE_Data1Label` and `SE_Data1` shown, `kT_MAPMedal` with the medal (`reward_medal`; none `kT_CMNNoMedal`), and `SE_Data2Label` `kT_CMNTopTime` (races, `ov_time_text`) or `kT_CMNTopScore` (`%d`) with the best (`0x155158`; 0 shows `-`).
  - **The paths** (`0x2066D8(map, name)`): the path objects (`abc1path`, `ara1path`… vectors on `Map`) by peak: `0x470FE8` six for peak 1, `0x471060` six for peak 2, `0x4710C8` five for peak 3. A name that is an object (or empty): each of the chosen peak's paths lit when it is that one, else dimmed. Else by name: `peak<n>racepath`/`fspath` dims the peak's paths and lights the mode's (`0x4710E0`: abc1, ara1, bra0; `0x4A2028`–`0x4A2048` the others, two each); `peak<n>racegroup`/`fsgroup` dims the peak's and lights the paths of the mode's entries before its challenge (3, 3, 2 races; 4 freestyle); `freeridegroup` lights all the peak's. Lit (1, 0.890196, 0.164706, 0.035294), dimmed (1, 0.870588, 0.517647, 0.133333) (gp−0x5520… and gp−0x5514…).
  - **The titles** (`0x202B20`): level 0 `SubTitle` `kT_240SelectPeak`, `SelectPeak` shown, `SP_Info`, `SelectPeakGoal`, `SelectEvent` hidden, `Locks` shown (no popup), `Indicators` hidden, `SP_Info` shown with the info page unless on Mountain; level 1 `kT_FESelPeakGoal`, `SelectPeakGoal` shown, `Locks` hidden, `Indicators` and `peak<b4>indicators` shown, `SPG_RaceFSEvents`, `SPG_FreerideGoals`, `SPG_EarningsGoals`, `SPG_InfoBack` hidden, shown by the mode in focus with the info page (always for earnings); level 2 `Locks` hidden, `kT_FESelRaceEvent`/`FSEvent`/`FREvent`, `SelectEvent` and the indicators shown, `SE_Info` with the info page, then `0x207478`. On Mountain or earnings the map tabs (`maptab`, `pdamaptab back`, `pdabtext1`, `pdaps2x`, `pdaxba`, `pdangca`) hidden, else in modes 2 and up shown.
  - **The picture** (`0x2039D8`: at level 0 `|map_mtn`, else `|map_peakA`–`C` (`0x440E58`), `%s%s.ssh` in `data/ui/mapgfx.big` through the async loader `0x1A3720`/`0x1A37A0`; `0x1A38F8` gives the old one back) and **the update** (`0x202870`, each tick after the input): once loaded (`0x1A39F8` = 3) `MapPic` takes the texture (`+0x78`) and fades in by 0.1 a tick (gp−0x5530) and is shown with the peak outlines (level 0) or `Indicators`; before, `MapPic`, the outlines or `Indicators` hidden; while not done, `P<n>you are here` shown only on the race's peak in modes 2 and up with the map page.
  - **The popup** (`0x203AA0`): without it `ConfirmPopup` hidden and `maptab` shown; with it (modes 2 and up) `ConfirmPopup`, `Popup2`, `kT_OVRCMNGoPeakNow` or `kT_MAPTransArea`, `kT_BTNOK` or `kT_CMNYes`.
  - **The events** (`0x2018F0(map, element, event)`; its sound player plays 4 refused, 6 accepted). **Focus** (1) and lost (2): the item's colour by the level's open flag; at levels 1 and 2 the highlight (`pghl`, `ehl`) moved to the item's place + 100 in y. **Chosen** (5): level 0 an item past 2 or a shut peak refused; else accepted, peaks 2 and 3 ask `player_event_new(…, 0xF or 0x10)` (in modes 2 and up a yes raises the popup), the peak set, level 1 (`0x2030E8`, `0x202B20`, `0x2039D8`); level 1 a shut mode refused, else the mode set, level 2; level 2 in modes 0 and 1 an open event: accepted, (mode 1: `be_set_mode(0)`) **the entry written into NewRace: the event at `0x535608`, gp−0x1F38 = 1, `newrace_set_kind`, `newrace_set_type`, committed** (mode 1 also clears `0x5302B8` when the kind changed and leaves the race, `race_leave`), `0x2018B0` (done, `MapPic` hidden), **returns 1**; a shut one refused (modes 2 and up: the popup, then free ride from it). **Back** (6): level 1 to level 0, level 2 to level 1 (with `0x202B20`); level 0 (mode 4: nothing; mode 3: the transport's) `0x2018B0`, **returns 1**. Square (7) only in modes 2 and up (the info page). **The state** (`fe_eventselect_event`): on chosen or back returning 1, online: `TransitionOut` and the state closes (`uistack_close_top`); else the flow's next (with the item's value) or back; given a state, the transition's message 1, `TransitionOut` played alongside, and the state pushed in place. Every other event goes to the map alone.
  - **After input** (`0x2027B8`): with Up or Down on the input (`+0x8C`, `+0x94`), the level's details again (0: `0x203D88`, `0x202B20`; 1: `0x2050E0`, `0x202B20`; 2: `0x207478`).
- **The rules** (`cFEStateRuleSelect`, id 20, 0x60 bytes, vtable `0x46ACD0`, `11my_rules`; read 2026-10-10 and ported). The screen: eleven rows, each a pair `0`–`9`, `a` (a label `<n>t` and a list box `<n>b`), in `Menu`; `rule help`, the arrows `arrw_left`/`arrw_right`, the threads `normal` and `greyedout`. **The setup** (`fe_rules_setup`, `0x191970`): the screen with its thread 0; **the rules offered by the event type** (`0x535612`) at `+0x48`, their count at `+0x50`: 0 race and 4 rival time `0x440C98`/`0x440CB8` (Continue, Super AI, Head Start, Start Event Full Boost, Unlimited Boost, No Boost, KO Boost Only, No Uber Tricks, No Uber Rails, No Knockdowns, Leak Adrenaline: 11); 1 slope style `0x440CA8` (Continue, Full Boost, Unlimited Boost, No Boost, No Uber Tricks, No Uber Rails, Multipliers, No Point Icons, No Checkpoints, Leak Adrenaline: 10); 2 half pipe, 3 big air, 5 rival points gp−0x1A58, −0x1A60, −0x1A50 (the same eight: Continue, Full Boost, Unlimited Boost, No Boost, No Uber Tricks, No Uber Rails, No Point Icons, Leak Adrenaline); any other type none. Power-ups (12) is never offered. The greyed counts (`+0x51` + rule, 15 bytes) cleared; the 32 bytes at `0x5302B8` cleared; the rows shown from the first (`fe_rules_show`); `Menu` made to wrap round (flag bit 7) and **made a menu over the rules** (`ui_menu_set_count` with their count, [ui.md](ui.md)), item 0 selected, and `rule help` given the first rule's help (`0x440C58`); then each row's list box made to run across, and the pairs past the last rule hidden and passed over. **The rows** (`fe_rules_show(state, first)`, `0x1913F0`): for each row with both its list box and its label, while rules remain from `first` on: the label the rule's name (`0x440C18`), the list box cleared, its value (`+0x18`) the rule, its choices by **the rule's kind** (`0x440C08`: 0 for Continue, 4 for Head Start, 1 for the rest; kind 1 `kT_CMNOff` 0 and `kT_CMNOn` 1; kind 4 `10s` 10, `5s` 5, `3s` 3, `kT_CMNOff` 0, `-3s` −3, `-5s` −5, `-10s` −10; the kinds 2 no/yes, 3 off/90%–60%, 5 0–5 (every value 0) and 6 the three skill levels belong to no rule); Continue's list box hidden, the others' choice the one with the rule's value (`fe_rules_get`, `0x192278`; none found, the choice is a stack byte, an index past the end leaving it). Then with `Menu` on Continue, the arrows hidden and the thread `normal`, else the thread `greyedout`; then the greyed rows. **The menu's questions** (`fe_rules_menu_query`, `0x191E80`): 4 (the window scrolled) shows the rows from that rule; **1 (may it stop on that rule)**: yes unless the rule's greyed count is 1 or more; a rule it may stop on gives `rule help` its help; on Continue the arrows hidden and `normal`, on another rule it may stop on the arrows shown and `greyedout`; 9 answers 0x100, the rest 0x101. Its pair question (`fe_rules_pair_query`, `0x191E40`): the pair `0` 0x101 (the thread and the sound), the others 0x100. **Its events** (`fe_rules_event`, `0x191CA0`): back (6) `fe_flow_back`, its answer pushed in place, and the 32 bytes at `0x5302B8` cleared; chosen (5, from a pair) when the pair's list box's value is 0 (Continue's row), `fe_flow_next` with the pair's value, pushed in place (so Next on a rule's row does nothing); 7 the options over it (`fe_options_new(…, 1)`, phase 1); **9 (a list box's choice changed)**: the rule (the list box's value) set to the choice's value (`fe_rules_set`), then `fe_rules_conflicts` (`0x1923B8`): each rule the changed one doesn't allow (bit `r − 1` of `0x440CC8`[rule] clear) is greyed once more and turned off when the new value isn't 0, else greyed once less (not below 0); then the greyed rows (`fe_rules_grey`, `0x1924C0`: for each of the first count (at most 11) rows, its label and list box greyed (the text's `+0xCC`, the list box's `+0xC4`, both given the colour `0x4C60C8`) and passed over while its rule's count is 1 or more, else neither). So Start Event Full Boost greys Unlimited Boost and No Boost; Unlimited Boost greys Full Boost, No Boost, KO Boost Only and Leak Adrenaline; No Boost Full Boost, Unlimited Boost, KO Boost Only and Leak Adrenaline; KO Boost Only Unlimited Boost, No Boost and No Knockdowns; No Knockdowns KO Boost Only; Leak Adrenaline Unlimited Boost and No Boost (`0x440CC8`: 0xFFFF, 0x3FFF, 0x3FFF, 0x3FE7, 0x1FCB, 0x1FD3, 0x3EE7, 0x3FFF, 0x3FFF, 0x3FDF, 0x3FFF ×4, 0x3FE7); a greyed rule keeps showing its old choice though it was turned off. Its end saves the menu (`fe_state_end_save_menu`). **Where each rule goes** (`fe_rules_set`, `0x1920C0`; `fe_rules_get` reads the same): 1 Super AI `0x5302D0` bit 2; 2 Head Start the word `0x5302D4`; 3 Start Event Full Boost `0x5302B8` bit 3; 4 Unlimited Boost `0x5302D0` bit 0; 5 No Boost bit 3; 6 KO Boost Only bit 4; 7 No Uber Tricks `0x5302B8` bit 4; 8 No Uber Rails `0x5302D0` bit 1; 9 No Knockdowns bit 5; 10 Multipliers bit 6; 11 No Point Icons bit 7; 12 Power-ups bit 8; 13 No Checkpoints bit 9 (which also drops the time limit, [ui.md](ui.md)); 14 Leak Adrenaline `0x5302B8` bit 5.
- **What the race reads of the rules** (2026-10-10, from the readers of `0x5302B8`–`0x5302D4`; the port carries them in `frontend::Setup::rules`, and the race reads them as `ssx3_ride::rules::Rules` (2026-10-10: `RaceSetup::rules` in `ssx3-game`'s `mode.rs`, the front end's or `--rules`; `Race::set_rules`; `ride-sim --race --rules`)). The words: `0x5302B8` + 12 × player (player 0's in Quick Play; the bragging rights fill both), `+4` a start in a hole (points), `+8` a head start; `0x5302D0` the global flags; `0x5302D4` the rules' Head Start. `rules_any_set` (`0x14F880`) is any of player 0's three words, `0x5302D0` or `0x5302D4` non-zero: then no records are kept (`score_records_allowed`, [backend.md](backend.md)). Cleared by `femodule_enter`, `fe_mainmenu_setup`, the rules' setup and back, `0x15C298`, and the map's mode 1 when the kind changes. By rule:
  - 1 **Super AI** (`0x5302D0` bit 2): `ai_init` (`0x10C758`) and the AI's skill ([ai.md](ai.md): skill 100, trick skill 1, special paths, the rubber band's mode 2, the class 2 for slots 1–2, else 1). Ported (`ai::Brain::super_ai`).
  - 2 **Head Start** (`0x5302D4`, seconds): the start delay `Rider+0xB30` is the largest of `0x5302D4` and the two players' `+8` (`rules_head_start_most`, `0x14F8E0`) less the rider's own: a player's `+8` (`rules_player_start_delay`, `0x14F818`, from `rider_apply_cheats`), an AI rider's `0x5302D4` (`rules_ai_start_delay`, `0x14F858`, from `ai_apply_cheats`). So a positive value holds the players back by it and a negative one holds the AI back. The gate's `race_go` (`0x12C028`) lets a rider go once its delay is at most the race's ticks since the start × 1/60, truncated; until then it rocks at the gate on its stick. Ported (`race::race_go`, `Board::gate_hold`).
  - 3 **Start Event Full Boost** (player bit 3): the meter starts full (`+0xB24`, `rider_apply_cheats`, [race.md](race.md); `rider_meter_start` from `rider_restart` reads it). The AI riders read player 0's word too (`ai_apply_cheats`).
  - 4 **Unlimited Boost** (`0x5302D0` bit 0): the meter's drain mode `+0x304` 0 (always full, `rider_meter_tick`; boost costs nothing, `rider_boost`), players and AI.
  - 5 **No Boost** (bit 3, before bit 0): drain mode 3 (the meter starts at 0 and `rider_meter_add` does nothing).
  - 6 **KO Boost Only** (bit 4): the meter mask `+0xB28` 2: only a rider punched into a crash fills it (`rivalry_punch_crash`'s kind 2; tricks are 1, multipliers 4, the world's 8, points 0x10; losses aren't masked).
  - Ported in `ssx3_ride::rules` (`Rules::rider`) and the meter in `trick.rs` (`Tricks::rules`).
  - 7 **No Uber Tricks** (player bit 4): `rider_set_uber_levels(0)` (`0x125958`): `+0xB2C` 0 (the constructor's 3), the level and its timer 0; else 8 **No Uber Rails** (bit 1): `rider_set_uber_levels(1)`, `+0xB2C` 1. Bit 0 of `+0xB2C` lets a full meter raise the trick level (`rider_meter_add`) and Ubers start (`grab_state` at `0x1355B4`, `ai_may_uber`, `ai_pick_tweak`); bit 1 lets an Uber grind start (`rail_spin` at `0x13265C`, the refusal's path otherwise). An AI rider reads only No Uber Rails (`ai_apply_cheats`), so No Uber Tricks leaves its Ubers alone. Ported (`Tricks::rules`).
  - 9 **No Knockdowns** (bit 5): `rider_knock` (`0x107E70`, at `0x1080FC`) takes a knock's size as 599.974, its crash threshold, so a knock that counts (40 cm/s or more) only wobbles ([rivals.md](rivals.md)). Ported (`Board::no_knockdowns`).
  - 10 **Multipliers**, 11 **No Point Icons**, 12 **Power-ups** (bits 6, 7, 8): the scripts' option native (`native_option`, `0x305ED8`, [scripts.md](scripts.md): parameter 0, 2, 1; 0 with the bit set, else 1). Ported (`Runtime::options`).
  - 13 **No Checkpoints** (bit 9): no checkpoints (`rider_checkpoint`, `0x10E558`: its record's place `+0xEC` into `+0xE8` either way, then, the bit clear and the event's type 1, a trick message, `0x1194C0`), no time limit (`rider_time_limit`, `0x125228`, only with the mode object's `+0x88`), no low-time warning (`time_warning_tick`), no clock (`hud_update`) and no checkpoint marks on the progress bar (`hud_draw_progress`, `0x2102C0`). A race has no time limit and isn't of type 1: nothing in it changes.
  - 14 **Leak Adrenaline** (player bit 5): drain mode 2 (0.023986 a second, `0x49B128`; like a race's, not at the gate, state 6).
  - Any rule set: no records (`Records::submit`'s `rules`, `rules_any_set`).
  - The bragging rights' other bits: 0 fast recovery (the recover difficulty `+0xB20` 2), 1 base character (stat points 1 in story mode), 2 half points (`trick+0x1C4` 0.5), `+4` the starting points (`trick_set_base`). `0x246620` (in `0x245EB0`, gameflow) reads the player's word too: not read.
- **The bragging rights** (`cFEStateBraggingRights`, id 20, 0x73C bytes, `65bragrights`; `fe_brag_setup` `0x192DB8`): handicaps for each of two players (columns at `+0x6D0`, `+0x704`), the list by the event type (`0x535612`): a race offers head start, full boost, fast recovery, no uber, leak adrenaline and base character; slope style, half pipe, big air and rival points drop the head start and add half points and start in a hole; rival time keeps the five after the head start. Labels `0x440D08` (`kT_OVRCMNGiveHeadStart`, `kT_FEGiveFullBoost`, `kT_OVRCMNGiveFastRec`, `kT_OVRCMNTakeNoUber`, `kT_OVRCMNTakeLeakAd`, `kT_OVRCMNTakeBaseChar`, `kT_OVRCMNTakeHalfPts`, `kT_OVRCMNStartInHole`); the choices: head start off/5 s/10 s/15 s/20 s, start in a hole off/3,000/5,000/10,000/15,000 points, the others no/yes. Online, some rows are hidden. **Where they go** (`fe_brag_set`, `0x193E18(…, player, handicap, value)`): a 12-byte record at `0x5302B8`, the second record (`+0x0C`) for player 0's column and the first for player 1's: head start → `+0x08`, start in a hole → `+0x04`, and bits of `+0x00`: fast recovery 0, base character 1, half points 2, full boost 3, no uber 4, leak adrenaline 5 (the same bits the rules set for 3, 7 and 14). Its update, input and events (`0x193370`, `0x193688`, `0x193930`: `kT_POPUPCMNCancelChallenge`) and the per-column helpers (`0x192728`–`0x1929A8`, `0x193F70`–`0x1940B8`) are skimmed.
- **The multiplayer circuit** (`cFEStateMPCircuit`, id 23, `108cct_select`; `fe_mpcircuit_event` `0x1A33D8`): a list box; moving plays the thread named after the item, select and back go to the flow.

## Bonus material and the rider's bio

**Bonus material** (`cFEStateBonusMaterial`, id 5, `146Bonusmat`; `fe_bonus_event` `0x195638`): items `1`–`3` play `data\movies\nfsxsell.mpc`, `nflxsell.mpc`, `st3xsell.mpc` (other games' trailers) in a `cFEStateVideoPlayer` child (0x280 bytes). **The bio** (`cFEStateRiderBio`, id 15, `14rid_prof`): the character's details from the Char interface (`DNALabels`, `DNAText`, `FavesLabels`, `BIOAutoScrollText` with `kT_FULLBIO1<name>`); read-only.

## The debug front end

The small FEModule (`fedebug_module_new`, `0x17F828`, 0x238 bytes, vtable `0x46D540`: `+0x0C` `0x17F8A8`, `+0x14` load `fedebug_module_load` `0x17F8D8`, `+0x1C` `0x17FB40`, `+0x24` `0x17FB20`, `+0x2C` `0x17FAD0`, `+0x34` tick `fedebug_module_tick` `0x17FC08`, `+0x3C` draw `fedebug_module_draw` `0x17FC60`). **It is reached from the title**: the title's choice 1 clears the game manager's `+0x60` and reloads the front end, which then builds this one. Its load: the debug font (`DebugFont`, `data/fonts/debugfnt.sfn`), the textures `data/textures/dot.ssh` and `data/fonts/menu.ssh`, and two menus: **`DebugMenu`** (0x8C48 bytes, `fedebug_menu_new` `0x17B220`, vtable `0x46D3D8`: `+0x14` its tick `0x17B550`, `+0x1C` its draw `0x17C668`) and **`LobbyMenu`** (0x1C18 bytes, `0x17D308`, vtable `0x46CF90`, on the debug menu classes of the tools area); the manager's `+0x74` picks which is shown. The tick runs the shown menu (unless leaving) and `0x17F340`; the draw sets an orthographic 640 × 480 view and draws `0x17F570` and the menu.

- **The debug menu** picks a world and an event and starts the game: its constructor sets one human, World Circuit, free ride (kind 4, type 12), scans the worlds (`0x17A6A8`, `0x17A8A0`, `0x17A9E8`: `data/worlds/*.big`), loads `data/textures/backs.ssh` (`0x17AD38`), shuts the online subsystems, sets the slots (pads 0 and 1, character 2 for player 0), the playlist (`playlist_load`) and the event (`0x535608`; event 22, the debug track, by name through `0x144B20`). Its tick (`0x17B550`, 4,376 bytes, skimmed) changes the race setup's kind, mode, type, AI count and slots from the pad and starts `cPreGameLoadScreen` or `cPreFELoadScreen`; its draw (`0x17C668`) prints `Game Path:`, `Game Mode:`, `Game Event:` with `0x17AE70`.
- **The lobby menu** (`0x17D420`, its `+0x14` `0x17D6F8` and `+0x1C` `0x17E638`) tests online play: fixed addresses `10.10.53.35`/`10.10.53.25` (`0x17D118`), a test account `please@get.lost` (`0x17E0A0`), the status texts `Connecting to network`, `Connecting to lobby`, `Creating account` (`0x17E638`), a room (`A.West`, `0x17D760`), and a race started through `cPreGameLoadScreen` (`0x17DB88`).
- `0x1797C8` is an empty function taking varargs (a debug print compiled out); `0x179808` (2,064 bytes) is the module's static initialiser, called with (1, 0xFFFF) by `0x17A018` from the constructors list.

## The 3D rider view and the outfit cache

**The rider views** (FEModule `+0xB0`, `0x1A03F8`: two of 0xCE0 bytes, `0x19E408`): `0x1A0540(views, player, character, flag)` asks for a character (`0x19E5C0`: the request is kept at `+0xC24`; a new character is swapped in four frames later, timed on the graphics manager's frame counter, `+0xCD4`), `0x1A0580` returns a player's view, `0x1A05A8` its mode; the tick (`0x1A0640`), draw (`0x1A05D0`), load (`0x1A04D0`) and release (`0x1A0500`). A view's fields met in the states: `+0xC1C`, `+0xC20` (celebrate on select, stop on back), `+0xCCC`, `+0xCD0` (the uber trick screen's preview), `+0x0C` the anim controller. It builds the rider's model (`AnimModel`, `cBoltOnFXInterface`, `0x19E998`), its anims (`RiderAnim`, `0x19EDB8`; per-character anim names `moby`…`viggo`, `fe_map`, `0x19EEC0`) and its bones by name (`head`, `hips`, the limbs, `board_rootg`, `board_childg`: `0x19E6B8`). **The outfit cache** (`BoltFileIndexManager`, FEModule `+0x1A70`, `0x19CE28`/`0x19CEA0`): loads and unpacks (`UncompressedData`, `0x19D038`) the outfit pieces' files for the views; `0x19DA48(cache, character, items, 9, 1, 0)` requests a character's outfit (11 callers), `0x19D288` is its tick. Skimmed.

## The front end's async loader

`fe_async_tick` (`0x1A3A28`, from the FEModule's tick and the GameModule's, [main.md](main.md)) runs **five texture slots** of 0x11C bytes: `+0x00` the file's name, `+0x100` its buffer, `+0x104` the async read, `+0x108` read asynchronously, `+0x10C` the size (68,000 bytes), `+0x110` the uploaded texture (−1 none), `+0x114` the state (`fe_async_state` `0x1A39F8` reads it, `fe_async_set_state` `0x1A3A10` sets it: 0 idle, 1 asked for, 2 reading, 3 loaded) and `+0x118` the frame (the graphics manager's counter, `+0x394`) after which to act. Each tick, for each slot: an idle or asked-for slot past its frame that still holds a buffer gives its texture back (the graphics manager's `+0x194`) and frees the buffer; an asked-for slot past its frame starts its read (`fe_async_start_load`, `0x1A3D10`: a 68,000-byte buffer tagged `FE Async Texture`, read at once, `0x3E1708`, or asynchronously, `0x3DF298`); a reading slot whose read is done (`0x3DF4D0` = 1) is loaded and uploaded (the graphics manager's `+0x174`). The tick runs after the UI engine's, so a slot's state 3 is seen by the UI the tick after its upload.

Read 2026-10-10 (ported: `ssx3_hud::fe_async`): **the requests** (`fe_async_request` `0x1A3720(loader, slot, async)`: the name in gp−0x1700, `|map_mtn`; `fe_async_request_indexed` `0x1A37A0(loader, index, slot, async)`: the name at `0x440E58` + index × 4, `|map_peakA`–`C`) write `%s%s` of the name and `.ssh` into `+0x00`, `+0x108` = async, and state 1; a name starting `|` is a member of the bigfile open (`data/ui/mapgfx.big`, `0x1A35C8`). **The release** (`fe_async_release` `0x1A38F8`): state 1 to 0; state 2: the read cancelled (`0x3DF528`), the buffer freed, 0; state 3: `+0x118` = the frame + 14 and state 0, so the tick frees the texture 15 frames on (the GS may still be drawing it); the new file waits as long, its read starting only past `+0x118` too. `fe_async_release_all` (`0x1A36D0`) releases the five; `fe_async_free_slot` (`0x1A3C28`) gives the first slot in state 0 (−1 none), without taking it. `0x1A3830` and the bigfile's open and close (`0x1A35C8`, `0x1A3620`) are skimmed.

## Input and sounds

**`FEUIInput`** (vtable `0x46CE10`, `0x17FE60`–`0x180528`): each query is an input action on the polled pad's input map (`+0x18`; `0x320710` pressed, `0x3206B8` its analogue value). The actions' ids are registered by name (`input_map_names`, `0x226BA8`) and their buttons defined in `DATA/CONFIG/INPUT.MAP`: 0x70 `UIStart` (Start), 0x71 `UISelect` (Select), 0x72–0x75 `UIUp`… (D-pad or left stick, repeating), 0x76–0x79 the same on the right stick, **0x7A `UINext` (Cross or Start), 0x7B `UIPrevious` (Triangle), 0x7C `UIOption` (Square), 0x7D `UIMisc` (Circle)**, 0x7E–0x85 the shoulder buttons pressed and held, 0x86–0x8F `UICheat…` (L1 + R1 held and buttons; nothing in this half reads them), 0x90 `UICamZoom` (L1 − R1), 0x91 `UICamRotate`, 0x92 `UICamPan` (the right stick), 0x93–0x96 the directions held, 0x97–0x9E the four buttons held and released. Its slots: `+0x1C` 0x70, `+0x24` 0x71, `+0x2C`–`+0x44` 0x7A–0x7D, `+0x4C`–`+0x84` 0x97–0x9E, `+0x8C`–`+0xA4` 0x72–0x75, `+0xAC`–`+0xC4` 0x93–0x96, `+0xCC`–`+0x104` 0x7E–0x85, `+0x10C`, `+0x114`, `+0x11C` 0x90, 0x92, 0x91 pressed and `+0x124`, `+0x12C`, `+0x134` their values, `+0x144` any button (`0x180370`: 0x71–0x7D, 0x90–0x92), `+0x164` select a pad, `+0x16C` the pad present, `+0x174` the poll (`0x2668D0`). So a movie is skipped with Start or Cross. **`FEUISound`** (`0x1A2E58`, vtable `0x468F88`; its play `0x1A2E90`) and the overlays' `OVUISound` (`0x1A2F70`, vtable `0x468F58`, play `0x1A2FA8`) play the UI's sound ids. A keyboard widget's helpers (`0x180578`–`0x180F60`: `keyboard_`, `cursor_`, `arrLeft`, `arrRight`, `keyboard_end`; its constructor `0x180578` has no caller) sit next to them.

## Online (skimmed)

The online states share a base (`fe_online_state_new`, `0x1A8538`, vtable `0x46B448`; destroy `0x1A8608`): `+0x69C` the popup shown, `+0x6A0` the state's popup (`fe_online_popup`, `0x1A9C88`, 92 callers: built once, 0x360 bytes, `fe_popup_new`), `+0x6C0` a string, `+0x6CC` a list. **When a child closes** (`fe_online_child_news`, `0x1A97F0`, in 138 vtables): its own popup closing runs `0x1A9518`; another child's result (its `+0x18`) moves on: 0x832 the memory card login (`0x1A9470`), 0x833 the online character select (`0x1A92A0`), 0x834 `0x1A9310`, 0x836 `0x1A9670`, 0x837 the chat room or the online main menu (`0x1A95B0`), 0x83D the login (`0x1A96A0`), 0x83E the network setup (`0x1A9748`), else `0x1A9408`. **Messages from the network** (`0x1A8E78`, the base's `+0xC4`, in 31 vtables): 0xDC opens **the lobby** (`cFEStateLobbyMenu`, 0xB84 bytes, `0x1BCBA0`, second half) unless `0x25D7B8` refuses; 0xEF the online main menu (`0x1BFC00`); 0xDD, 0xDE, 0xE0, 0xE1 go to the parent state; 0x102 is a network error (`time`: interrupted, `0x1A8FD0`; else the account error popup, `0x1A9CF8`); 0x115, 0x116 disconnected (`0x1A9968`). Other shared helpers: `0x1A8A78` (48 callers: the next state in, after `TransitionOut`), `0x1A8950` (30: the help popup, `cFEStateNetHelpPopup`), `0x1A9BF8` (78), `0x1A9188` (12), the yes/no and on/off labels (`0x1A9A50`, `0x1A9AF0`), the network errors (`0x1A8FD0`, `0x1A9968`: `kT_POPUPCMNNetInterrupted`, `kT_POPUPCMNDisconnected`; `0x1A9CF8`, 3,312 bytes, the account errors).

The states, by their screens (constructor; tag):
- `279EAMessenger` (`0x1A3E00`; `cFEStateNetMessenger`): EA Messenger: find a player by persona (`kT_231FindPlayer`, name length, found, not found, looking for yourself), buddies online, messages; the buddy list (`0x1A58D0`–`0x1A73C8`: names, locations, message, blocked and challenge icons).
- `282ReadPrivateMessage` (`0x1A77D8`, id 73; `cFEStateReadMessagePopup`) and the message object (`cPrivateMessage`, `0x1A7F10`).
- `204use_existing_account` (`0x1AC048`, id 53; `cFEUseExistingAccount`): account name, password, forgotten password, mailing them.
- `220select_persona` (`0x1AD168`, id 56; `cFEStateSelectPersona`): create or pick a persona (length and profanity checks, the ESRB notice for Europe).
- `240challenge_popup` (`0x1ADE08`; `cFEStateChallengePopup`): set up a challenge (peak, event, course, ranked game, CPU riders, power-ups).
- `241challenge_received_popup` (`0x1AFE40`; `cFEStateChallengeReceivedPopup`): accept or decline, with the challenger's rank and connection.
- `245online_char_select` (`0x1B0F98`, id 65; `cFEStateOnlineCharacterSelect`): the characters with the opponent's attributes; cancelling the challenge.
- `235chat_room` (`0x1B1FC0`; `cFEStateChatRoom`): the room's players (elite, advanced, voice), chat history, challenging, abuse reports.
- `200net_config` (`0x1B3FB0`, id 49; `cFEStateNetConfig`): the network adapter's configurations from the memory card, the DNAS authentication popup, warnings.
- `205AuthenticatingDNAS` (`0x1B62D0`; `cFEStateAuthDNAS`), `207DNASerror` (`0x1B6B00`; `cFEStateAuthDNASError`).
- `cFEStateNetAccountMem` (`0x1B6F18`): the EA account file on the memory card (`kT_POPUPCMNEABigLogin`, checking, overwrite, not formatted, load, save and delete failures; `0x1B7118`, 46 callers).
- `210create_step1` (`0x1B8938`; `cFEStateCreateStep1`): creating or editing an account, continued in the second half.

## World Circuit

Read 2026-10-11, as far as the mountain; ported (`ssx3_hud::frontend`, `ssx3_hud::loading::LoadScreen::conquer`, `ssx3-game`'s free ride).

- **The way in.** The main menu's `1conquer` (value 11) sets the race setup's mode 0 and goes to the character select (player 0), as Quick Play does; the character select's choice then **starts the game at once** (`fe_flow_next`): no character setup, no map, no rules. The setup is free ride (kind 4, type 12) at the character's last place, `charsave_last_place` (`0x146D98`: the word at `+0x27C` of the character's record in the rider's profile, the slot's character), or event 14 (Happiness) while the record's `+0x000` says the career is new (`charsave_reset` sets it, and `+0x27C` to 0x11; its writers in play aren't followed); NewRace's gp−0x1F38 = 1 and committed; gp−0x1714 = 1; `cPreGameLoadScreen`.
- **The load screen** (`gameloadscreen_load`, `0x232CF8`): `cGameLoadStateOutLodge` when gp−0x1718 (out of the lodge) is set (it is cleared), else in World Circuit outside the challenges (kinds 5, 6) **cGameLoadStateConquer** (0x48 bytes, vtable `0x47C2C8`; gp−0x1714 cleared): `gameload_conquer_setup` (`0x245440`) loads `110ctrl_load` with its thread 0 and draws (the elements' `+0x4C`) `CtrlPS2_default` and `default text` when player 0's controller configuration (`0x147618(NewPlayer, 0)`) is 0, else `CtrlPS2_pro` and `pro text`; `gameload_conquer_transition_in` (`0x2455C8`) prints the load into `%` as `%3d%%`. Otherwise `cGameLoadState` (the course picture) as in Quick Play.
- **Free ride** (handler 2, `gmhandler_freeride_setup`, `0x23B048`): the heat 1, `+0x98` = 1, `+0x10` = `+0x14` = 0 (no AI riders), every slot's character −1 but the player's, the results cleared (`+0x24`), **`+0x9C` = 1** (done from the start), `+0x70` = `+0x74` = 1, `+0x6C` −1, `+0x78`–`+0x94` 0. The GameModule's start (state 10) goes straight to riding (4) outside the back country, else to state 1 with parameter 1 (no intro in free ride); free ride has no screen before (state 2's gp−0x9F4 = 2) and no countdown (state 3 goes on), its finish no screen; after its results state 14 opens the transport map (overlay 33 in mode 3 or 4).
- **Into an event and back** (read 2026-10-11, ported: `ssx3_hud::overlay`, `ssx3_hud::eventselect`, `ssx3_hud::flow`, `ssx3-game`'s `hud.rs`). Free ride's Start opens pause menu 3 (Return, Transport, Session, Messages, Audio, Options, Quit to Main; [ui.md](ui.md)); **Transport** opens the transport map in mode 2 (*The transport map*, above); an event and Yes: state 14 with parameter 1 for that event ([gameflow.md](gameflow.md)), which for the event raced puts the player at its transport spot (state 15) and for another streams it in behind the transport's cinematic. Riding into the event's start volume (`RaceRideState`, native 67, [scripts.md](scripts.md)) runs `section_enter_event`: NewRace's kind and type by the volume's ride state, state 1 with parameter 1, and the event runs as World Circuit's (its heats, [race.md](race.md)). Its results' Go To Map (gp−0x9F4 = 4) is state 14 with parameter 2: the transport map in mode 4 (3 after free ride beyond the courses), where an event must be chosen; the event raced again puts the player back at its start in free ride (state 15), another goes there. Pause menu 1 (a World Circuit event: Return, Restart Event, Messages, Audio, Options, Give Up) gives up through dialog 28 (`rider_mark_dnf`); Quit to Main in World Circuit asks dialog 38 (save before quitting) first.
- **What the port does differently** ([deviations](../deviations.md), *The front end*): the event's sections aren't streamed in place, so going to another event (state 14's phase 2) and entering an event from its volume load that event's course afresh (`race_leave(…, 1)`'s way: PreGameLoad, cGameLoadScreen), the transport arriving as state 15 places the player; state 15 over a race (its AI riders) does the same; the transport's and the lodge's cinematics (channel 1's sequences 0xB, 0x16, 0x17, 0x1E, `0x27A588`) aren't played; Session (32), Messages (34) and Audio stay unported; Options (7) is ported (2026-10-11, [ui.md](ui.md) *The options overlay*: the HUD option, the cameras, the sound's sliders and switches, Save in free ride); the save dialog's Yes and the options' Save write the profile at once (`memcard_save_state_new`, `0x2110D0`, whose memory card screens aren't ported; `--save`'s card, else the career in memory only), and in World Circuit the card is written only then. **The peaks' popup** (read 2026-10-11 from `map_event`'s disassembly, `0x2019C8`–`0x201C14`; ported, `ssx3_hud::eventselect`): at the peaks, peak 2 or 3 chosen (open) in modes 2 and up while `player_event_new(NewPlayer, 0, 0xF or 0x10)` says the peak's back-country event was never started (the record's `+0xACC` bit clear) raises the confirm popup about that event's free ride (the free ride places' entry copied to `+0x260`, 0x6C bytes: peak 2's fifth, `0x478E88`, Ruthless; peak 3's first, `0x479038`, The Throne), `+0x2CC` = 1, the info page off (`0x203D00(0)`), the details (`0x203D88`), then the level shown again (`0x2030E8` with gp−0xB54), its titles (`0x202B20`) and the popup (`map_popup_show`); Yes transports there. The bit is set by `player_event_mark` (`0x145DD0` → `charsave_set_event_done` `0x1524A0`) from state 10's leave (`gamestate_start_leave`, `0x235740`) in World Circuit, for the event started (ported: `Career::mark_event`). A trick event's medal and prize are given as a race's (2026-10-11, [events.md](events.md) *What's left*).
- **What's next**: the lodge (state 14 with parameter 0 opens overlay 31, `98enterlodge`, and `cFEStateLodge`; asked for by the zones' native 68 in mode 4, [scripts.md](scripts.md), which the port runs in World Circuit since 2026-10-11 with mode 3's transport map; the overlay, the lodge's cinematics and `cFEStateLodge` aren't read, and the port treats the overlay as left at once), the info page and the goals' pages, the pause menu's Session (32), Messages (34) and Audio (the front end's audio options), state 11 and the back country's start sequence (state 10's side state, the intros 0x1D…), the milestones and reward notices (`reward_grant_milestone` and the rewards' list 16, [backend.md](backend.md)), the memory card's save screens (36, `memcard_save_state_new`), what `Rider+0x480` (given up) does to the player's own tick, and where the career's last place (`+0x27C`) is written.

## Open questions

- Five cheat code hashes without their text (Unknown Rider, the peak 2 pass, the two unnamed reward kinds, the outfit items of types 1–3).
- The character save's `+0x000` flag sends a new career to event 14 (Happiness) for its first free ride; whether that is the intended start or a placeholder.
- The HUD option's three items' values (set by the screen, not read).
- The greyed colour `0x4C60C8` (bss, no store found): (0.5, 0, 0, 0) in PCSX2's memory, black at half the alpha; the rules' greyed rows show dimmed ([ui.md](ui.md)).

## The port

`ssx3_hud::frontend` has the path from the title to a Quick Play race: the background and the transition residents, the title, the main menu, the character select (its stats' bars through `ssx3_hud::ui`'s progress element), the character setup, **the event select** (`ssx3_hud::eventselect`: the map object on the front end's map, mode 0, its three levels, the lists, the colours, the paths, the details, the event written into the setup) and the rules (`fe_rules_*`: the rows as pairs of a label and a list box, the menu over the rules, the greying, the 32 bytes at `0x5302B8` as `frontend::Rules`) on the stack (`uistack_push_replace` and the phases as `crate::overlay` has them), the flow's cases for them, the menu memory and the setup they write (`frontend::Setup`: the mode, the slots' characters, the event, its kind and type, `Setup::course` its code (`ARA1`, the section's and the stream index location's name), the rules). `ssx3-game --frontend` draws it. What it doesn't have (the 3D rider views, music, sounds, movies, the memory card check, every other state, the career behind the map: a new one) is in [deviations](../deviations.md), *The front end*. The race is entered in the same app (2026-10-10, `ssx3-game`'s `mode.rs`) on the event's course (`Setup::course`, the stream index's location of that name): the front end and the race are a Bevy state each, the race built on entering from the setup (`RaceSetup`: the course, the player's character, the front end's `Setup`) and taken down on leaving (`race_leave`), every entity and resource it made dropped; the mountain is loaded again for each race, as the GameModule's load builds the World (`world_new`) and its destroy frees it. Leaving comes back to the title (`Frontend::reenter`): the FEModule is loaded and entered again, which resets the menu memory and, with the resume word (gp−0x172C) at 0 after Quick Play, starts at the title; the back end's setup and rules (cleared only on the first enter) and the title's wait (once per boot) carry over. The resume word is written only by `0x1F7328` (39, the lodge: an overlay's yes/no, whose Yes with its `+0x18` at 0 sets it and calls `race_leave(…, 0)`, with 1 closing the dialog as Back does) and by the online code (`0x1DCCF0`, `net_peer_tick`); FELoad reads it. The map's picture (2026-10-10): the async loader (`ssx3_hud::fe_async`, ticked after the UI) and `map_ask_picture`, `map_update`, `map_exit` as read; the icon's `+0x78` texture is `ssx3_hud::ui::Icon::loaded` (`Source::Loaded`), the files read from `MAPGFX.BIG` by `ssx3-game`'s `frontend.rs`. The race is reached and left through the loading modes ([gameflow.md](gameflow.md), *The loading screens*; `ssx3-game`'s `loadscreen.rs`), and the FEModule's mode base fades and holds it 12 ticks as it leaves. Next: the race reading the rest of `Setup` (its kind; the rules act, *What the race reads of the rules*).

## Functions

Every function in `0x1797C8`–`0x1B8C80` has a row, alone or in its family (a range with its count).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1797C8` | — | skim | An empty function taking varargs: a debug print compiled out. |
| `0x179808` | — | skim | The module's static initialiser (2,064 bytes). |
| `0x17A018` | — | skim | Calls it with (1, 0xFFFF), from the constructors list. |
| `0x17A038`–`0x17AD08` (13) | — | skim | The debug menu's world list: scanning `data/worlds/*.big`, its entries and the selection. |
| `0x17AD38` | — | skim | Loads `data/textures/backs.ssh` (`BackTID`). |
| `0x17AE70` | — | skim | The debug menu draw's text helper. |
| `0x17B220` | `fedebug_menu_new` | read | The debug menu: one human, World Circuit free ride, the worlds, the slots, the playlist, the event. |
| `0x17B550` | — | skim | The debug menu's tick: the race setup from the pad; `cPreGameLoadScreen` or `cPreFELoadScreen`. |
| `0x17C668` | — | skim | The debug menu's draw: `Game Path:`, `Game Mode:`, `Game Event:`. |
| `0x17D078`–`0x17D2D0` (5) | — | skim | Debug menu helpers: the test servers (`10.10.53.35`, `.25`), `Continue`. |
| `0x17D308` | — | skim | The lobby menu's constructor (`LobbyMenu`, vtable `0x46CF90`). |
| `0x17D420`–`0x17E638` (19) | — | skim | The lobby menu's methods: rooms (`A.West`), addresses (`%d.%d.%d.%d`), the test account (`please@get.lost`), the connection's steps, the race start (`0x17DB88`). |
| `0x17F340`–`0x17F570` (2) | — | skim | The debug module's text tick and draw. |
| `0x17F828` | `fedebug_module_new` | read | The small FEModule. |
| `0x17F8A8` | — | skim | Its destroy. |
| `0x17F8D8` | `fedebug_module_load` | read | The debug font, textures, the two menus. |
| `0x17FAD0`–`0x17FB40` (3) | — | skim | Its enter, may leave, leave. |
| `0x17FC08` | `fedebug_module_tick` | read | The shown menu's tick. |
| `0x17FC60` | `fedebug_module_draw` | read | Orthographic 640 × 480, the menu's draw. |
| `0x17FE60`–`0x180528` (41) | `feuiinput_…` | read | `FEUIInput`'s queries: input actions 0x70–0x9E on the polled pad (above). |
| `0x180578`–`0x180F60` (13) | — | skim | A keyboard widget (`keyboard_`, `cursor_`, `arrLeft`, `arrRight`); its constructor has no caller. |
| `0x181100` | `fe_charselect_new` | read, ported | The character select for a player; the pads left. |
| `0x1811B8` | `fe_charselect_setup` | read | `08sel_char`, the camera, the rider view. |
| `0x1812A8` | `fe_charselect_exit` | read | Outside World Circuit, the rider view's preview stopped; the base exit. |
| `0x181318` | `fe_charselect_transition_in` | read, ported | Entering again: the stats of the slot's character; never says done (the screen's thread does). |
| `0x181378` | `fe_charselect_start` | read, ported | The cursor on the slot's character. |
| `0x181470` | — | skim | Its draw. |
| `0x181490` | `fe_charselect_update` | read, ported | `fe_charselect_view_update`, then the base input. |
| `0x1814C0` | `fe_charselect_input` | read | The sticks: turn, zoom, height. |
| `0x181690` | `fe_charselect_object` | read, ported | Names the items `0`–`9`; the title. |
| `0x181858` | `fe_charselect_event` | read, ported (not the view) | Focus, select, back, options, profiles. |
| `0x181C40` | `fe_charselect_show_stats` | read, ported (not the bars) | The seven stats and the overall. |
| `0x181F60` | `fe_charselect_view_update` | skim | The rider view's camera and pose each tick (the turn `+0x60`; on the first, the view's anim 0x1B2); runs while `+0x80` and the view's model is in. |
| `0x182290` | `fe_cheatchar_new` | read | The cheat character select: the character's face and its extra characters. |
| `0x182490`–`0x1824F8` (2) | — | skim | Its setup (`131cheat_char`) and the pictures (`6pics`, `arrowright`). |
| `0x182700` | `fe_cheatchar_event` | read | Focus, select (the slot's `+0x4C`), back. |
| `0x182878`–`0x1828E0` (2) | — | skim | Its `+0xA4`; `0x1828E0` a helper. |
| `0x182930` | `fe_charsetup_new` | read | The character setup (id 12). |
| `0x182998` | `fe_charsetup_setup` | read, ported | `09set_char`, the items. |
| `0x182C78` | — | skim | Its exit. |
| `0x182CA8` | `fe_charsetup_update` | read, ported | The base input, then `0x182F30` (the view). |
| `0x182CD8` | — | read, ported | Its `+0xA4`: misc 0x100, else 0x101. |
| `0x182CF0` | `fe_charsetup_event` | read, ported | Select, back, options. |
| `0x182E28` | `fe_charsetup_show_rider` | read, ported (the name) | `rider name` the slot's character's first name (Char interface); the camera from (0, 200, 0); the view's preview on (`0x183240(…, 1)`), `+0x48` = 1, `0x182F30`. |
| `0x182F30`–`0x183240` (2) | — | skim | `0x182F30` the view; `0x183240` stops the view's preview. |
| `0x1832A8` | `fe_riderdetail_new` | read | The rider details (id 13). |
| `0x183318` | — | skim | Its setup (`154rider_details`). |
| `0x183440` | `fe_riderdetail_start` | read | `Option_1`–`5` as 5–9. |
| `0x1835C0`–`0x183638` (3) | — | skim | Its before-draw, draw, update. |
| `0x183668` | `fe_riderdetail_child_news` | read | The cheat character or the nickname back. |
| `0x183780` | `fe_riderdetail_event` | read | Rewards, cheat character, uber tricks, nickname, bio. |
| `0x183B08` | `fe_ubertrick_new` | read | The uber tricks (id 18). |
| `0x183B78`–`0x184898` (8) | — | skim | The uber trick screen's helpers: highlights, the trick list (`Trick%02d`), the price and money (`cost_num`, `have_num`), the buttons (`MenuTrick`, `Checkboxes`). |
| `0x184A20`–`0x184CD0` (5) | — | skim | Its setup (`66ut_btnmap`), exit, start, transition, update. |
| `0x184FB0` | `fe_ubertrick_child_news` | read | After the buy popup: the price spent, the trick owned. |
| `0x1850F0` | — | skim | Its objects (`indy`, `mute`, `done`). |
| `0x1852D8` | `fe_ubertrick_event` | read | Focus, select, back, preview. |
| `0x185A48` | — | skim | Its `+0xA4`. |
| `0x185A88`–`0x186520` (9) | — | skim | The credits (`cFEOptionsCredits`): constructor, setup (`26credits`), start, draw (the scrolling text), input, update, events. |
| `0x186588` | `fe_state_start_restore_menu` | read, ported | The menu back on its remembered item. |
| `0x186618` | `fe_state_end_save_menu` | read, ported | The menu's item remembered. |
| `0x186680` | `fe_eventselect_new` | read | The event select (id 19). |
| `0x1866C8` | `fe_eventselect_setup` | read, ported | `Map`, `femap_template`, the map's mode 0, the map object. |
| `0x186778`–`0x1867E8` (4) | — | read | Its `+0x94`, `+0x3C`, `+0x34` (`uistate_start` first), `+0x2C`: passed to the map object (*The event select*). |
| `0x186818` | `fe_eventselect_event` | read, ported | The map's events; the flow when it is done. |
| `0x1869C0`–`0x186A48` (4) | — | read | Its `+0xA4`, `+0x44`, `+0x4C`, `+0x64`: passed to the map object. |
| `0x186A78`–`0x187AA8` (22) | — | skim | The memory card check at start-up (`cFEStateMemCard`, `06cAutoload`): constructor, setup, update, the messages, the save file search. |
| `0x187C80`–`0x187D28` (4) | — | skim | `122bAutosave`'s state (never built). |
| `0x187DA8` | `fe_cheat_code` | read | The cheat codes (table above). |
| `0x188810` | `fe_options_new` | read | The options (id 24). |
| `0x188870`–`0x1888E0` (2) | — | skim | Its setup (`18options`) and objects. |
| `0x1889F0` | `fe_options_event` | read | Cheat codes, done, the screens. |
| `0x188CC8`–`0x188CD8` (2) | — | skim | Its input and `+0xA4`. |
| `0x188D78` | `fe_options_child_news` | read | The save question's answer. |
| `0x188EC8` | `fe_options_ask_save` | read | "Save the options?". |
| `0x188F58` | `fe_optgame_new` | read | The game options' constructor (id 28). |
| `0x188F98` | `fe_optgame_setup` | read | Language, speed units, widescreen. |
| `0x189628`–`0x1899A8` (4) | — | skim | Its start, the reset's answer, `+0xA4`. |
| `0x1899B8` | `fe_optgame_event` | read | The changes applied; the popups. |
| `0x189D98` | — | skim | Refreshes the rows. |
| `0x18A290` | `fe_optsound_new` | read | The sound options' constructor (id 29). |
| `0x18A2D0`–`0x18A8F8` (5) | — | skim | Its setup (`141advsettings`), the reset's answer, small methods. |
| `0x18A908` | `fe_optsound_event` | read | Speakers, sliders, DJ, arcade. |
| `0x18B3B8`–`0x18BF30` (2) | — | skim | The rows' labels and values; `0x18BF30` applies the speaker mode. |
| `0x18C120` | `fe_opthud_new` | read | The HUD options' constructor (id 30). |
| `0x18C160`–`0x18C2A8` (4) | — | skim | Its setup (`21hud_opt`), start, the reset's answer. |
| `0x18C2D8` | `fe_opthud_event` | read | Focus sets the HUD option. |
| `0x18C4B0` | — | skim | A menu helper. |
| `0x18C690` | `fe_optcontrol_new` | read | The controller options' constructor (id 31). |
| `0x18C6D8`–`0x18C948` (3) | — | skim | Its setup (`22control`), start, the reset's answer, small methods. |
| `0x18CA48` | `fe_optcontrol_event` | read | Vibration, the control layout. |
| `0x18CD18`–`0x18CF88` (4) | — | skim | Its other methods; `0x18CF88` the layout's text. |
| `0x18D090` | `fe_optcontrol_update` | read | Stops the test rumble after 60 ticks. |
| `0x18D140` | `fe_pad_rumble` | read | A DualShock's two motors from two strengths. |
| `0x18D278` | `fe_saveload_new` | read | The save and load screen's constructor (id 32). |
| `0x18D2B8` | — | skim | Its setup (`25saveload`). |
| `0x18D320` | `fe_saveload_object` | read | The items' values. |
| `0x18D3F8` | `fe_saveload_predraw` | read | Greys out replay and new game in the lodge. |
| `0x18D470`–`0x18D498` (2) | — | skim | Its `+0xA4` and the confirmation's answer. |
| `0x18D680` | `fe_saveload_event` | read | The flow, the new game confirmation. |
| `0x18D828`–`0x18E548` (9) | — | skim | The device select (`120MCselect`): constructor, setup, events, the button texts, the card's text. |
| `0x18EAD0`–`0x18EB78` (3) | — | skim | The profile select (`05sel_prof`, never built). |
| `0x18ECD8` | `fe_profileload_new` | read | The profile load: kind, player. |
| `0x18EE00`–`0x18FA10` (9) | — | skim | Its setup (`93profile_load`), the button help, the file list (`player%d`). |
| `0x18FB28` | `fe_profileload_finish` | read | Back, free ride, or the title. |
| `0x18FCA8`–`0x18FCD0` (2) | — | skim | Its exit; `0x18FCD0` goes on with the save. |
| `0x18FDC8` | `fe_profileload_event` | read | Load, the name, delete, cancel. |
| `0x1902F8`–`0x1907A0` (4) | — | skim | The save and load titles and help (`Title_SaveProfile`, `Title_LoadProfile`). |
| `0x190890`–`0x191308` (9) | — | skim | The bio (`cFEStateRiderBio`, `14rid_prof`): constructor, setup, the details, events. |
| `0x191398` | `fe_rules_new` | read, ported | The rules (id 20, 0x60 bytes, vtable `0x46ACD0`). |
| `0x1913F0` | `fe_rules_show` | read, ported | The rows from a first rule: labels, choices, values; the threads. |
| `0x191970` | `fe_rules_setup` | read, ported | `11my_rules`; the rule list by event type; the menu over it. |
| `0x191C80` | `fe_rules_start` | read, ported | `uistate_start`. |
| `0x191CA0` | `fe_rules_event` | read, ported | Continue, back, options, a change. |
| `0x191E40` | `fe_rules_pair_query` | read, ported | Its `+0xAC`: the first row's pair 0x101, the others 0x100. |
| `0x191E80` | `fe_rules_menu_query` | read, ported | Its `+0xA4`: may the menu stop on a rule (the help, the arrows, the threads); the rows scrolled. |
| `0x1920C0` | `fe_rules_set` | read, ported | Where each rule goes. |
| `0x192278` | `fe_rules_get` | read, ported | A rule's value. |
| `0x1923B8` | `fe_rules_conflicts` | read, ported | The rules a change greys out (`0x440CC8`). |
| `0x1924C0` | `fe_rules_grey` | read, ported | The greyed rows. |
| `0x192728`–`0x1929A8` (7) | — | skim | A two-column selector used by the bragging rights. |
| `0x192D38` | `fe_brag_new` | read | The bragging rights (id 20). |
| `0x192DB8` | `fe_brag_setup` | read | The handicaps by event type. |
| `0x193348`–`0x193D30` (8) | — | skim | Its update, input, events, the cancel popup, the help. |
| `0x193E18` | `fe_brag_set` | read | Where each handicap goes. |
| `0x193F70`–`0x1941E8` (5) | — | skim | A handicap's current value; the online exits. |
| `0x194478` | — | skim | A helper. |
| `0x1944D0` | `fe_item_grey_out` | read, ported | Disables an item and caps its alpha at 0.5. |
| `0x194560` | `fe_background_setup` | read, ported | `snowanim` with its thread 0. |
| `0x1945C0` | `fe_transition_setup` | read, ported | `transition` (`+0x48`) and `whitefade` (`+0x4C`), no thread. |
| `0x194638` | `fe_transition_event` | read, ported | `end`: the state's drawn bit and the screen's root's cleared; `start`: set. Answers 0. |
| `0x1946E0` | `fe_transition_message` | read, ported | 0: `transition`'s root shown, its thread 0, sound 0xF; 1: `whitefade`'s, silent. |
| `0x194770` | `fe_title_new` | read, ported | The title (id 0). |
| `0x1947B0` | `fe_title_setup` | read, ported | `06title`, music screen 0. |
| `0x194830` | `fe_title_transition_in` | read, ported | Enables the menu once the boot's 300 ticks have run out (gp−0x1930). |
| `0x1948E0` | `fe_title_update` | read, ported | The 30-second attract timer. |
| `0x1949B8` | — | skim | An empty method. |
| `0x1949C0` | `fe_title_object` | read, ported | `tReal`'s value. |
| `0x194A18` | `fe_title_event` | read, ported | Select → the flow. |
| `0x194A80` | — | read, ported | Its `+0xA4`: chosen 0x101 (thread and sound), else 0x100. |
| `0x194A98` | `fe_mainmenu_new` | read, ported | The main menu (id 2). |
| `0x194AE0` | `fe_mainmenu_setup` | read, ported | `07main_men`, online shut, pads counted. |
| `0x194C28` | `fe_mainmenu_predraw` | read, ported | What is greyed out. |
| `0x194D50` | `fe_mainmenu_object` | read, ported | Each item's value: `1conquer` 11, `2quick play` 9, `3multi play` 22, `4bonus material` 5, `5online` 49. |
| `0x194E08` | `fe_mainmenu_update` | read | The pads counted; the cursor off Multiplayer. |
| `0x194EE0` | `fe_mainmenu_event` | read, ported | The modes, options, the seven presses. |
| `0x195320` | — | read, ported | The main menu's `+0xA4`: chosen 0x101 once `+0x48` is set, else 1; misc 0x100; else 0x101. |
| `0x195360` | — | skim | Its child's news. |
| `0x1954D0` | `fe_bonus_new` | read | Bonus material (id 5). |
| `0x195510` | — | skim | Its setup (`146Bonusmat`). |
| `0x195578` | `fe_bonus_object` | read | Items `1`–`3` as 0–2. |
| `0x1955F0`–`0x195618` (2) | — | skim | Its small methods. |
| `0x195638` | `fe_bonus_event` | read | Plays a trailer. |
| `0x195730` | `femodule_base_new` | read | The mode base, camera, rider views, outfit cache, UI engine, particle textures. |
| `0x195808`–`0x195928` (3) | — | skim | The base's methods. |
| `0x195980`–`0x195FA8` (11) | — | skim | The localised strings: `LocaleFile`, the load (`0x195C18`), the enter (`0x195E90`). |
| `0x196028` | `fe_audioopt_new` | read | The audio options. |
| `0x196180`–`0x1963B0` (4) | — | skim | Its setup (`140audio`, `142audio_pda`), exit, start, transition. |
| `0x196578` | `fe_audioopt_object` | read | The items and boxes. |
| `0x196718` | `fe_audioopt_event` | read | The radio mode, editing, the help. |
| `0x196B40` | — | skim | Its `+0xA4`. |
| `0x196BC8` | `fe_radio_new` | read | The radio: masks, money. |
| `0x196DE8` | `fe_radio_setup` | read | `16radio` or `143radio_pda`; the HUD hidden in a race. |
| `0x196EB8`–`0x196FD0` (4) | — | skim | Its exit, start, transition, objects (`CurrentSong`, `CurrentArtist`). |
| `0x197538` | `fe_radio_event` | read | Toggle, buy, back. |
| `0x197808` | — | skim | Its `+0xA4`. |
| `0x197A10` | `fe_radio_child_news` | read | After the buy popup. |
| `0x197B10`–`0x198628` (11) | — | skim | The radio's helpers: the list (`kT_16NowPlaying`), the count (`kT_OVRCMNSongsInList`), the help, the buttons. |
| `0x198708` | `fe_radio_show_song` | read | Title, artist, free or price. |
| `0x198910` | `fe_radio_buy_song` | read | Records the purchase. |
| `0x1989C0` | `fe_radio_open_buy` | read | The buy popup: free songs left, or the price. |
| `0x198AC0`–`0x198AF0` (2) | — | skim | A song's title and artist. |
| `0x198B20` | `fe_radio_song_price` | read | 5,000. |
| `0x198B28` | `fe_format_money` | read | A sum of money as text, by language (24 callers). |
| `0x198DF0` | `fe_charequip_new` | read, ported (equipping) | The outfit shop. |
| `0x199278`, `0x1993D8`, `0x199458`, `0x199490` | `fe_charequip_setup`, `_start`, `_end`, `_object` | read, ported (equipping, not the view) | Its setup (`12equ_char`), start, end, objects (*Equipping in detail*). |
| `0x199180`, `0x199388` | — | skim | Its destroy and exit. |
| `0x199970`, `0x199A70`, `0x199F58` | `fe_charequip_update`, `_input`, `_query` | read, ported (equipping, not the view) | Its update (`loading text`), its input (the view turned and zoomed by the right stick), its `+0xA4`. |
| `0x19B1B8`, `0x19B008`, `0x19B650`, `0x19B550`, `0x19B818`, `0x19BF20`, `0x19BC18`, `0x19BBD8`, `0x19BCC8`, `0x19BD80`, `0x19A270`, `0x19A9F0`, `0x19AA40` | `fe_charequip_fill`, `_folder_owned`, `_rows`, `_rows_equip`, `_row`, `_toggle`, `_heading`, `_show_money`, `_bar`, `_bar_prospect`, `_start_equip`, `_focus`, `_focus_equip` | read, ported (equipping) | The list, the rows, putting on, the heading, the money, the bars, the start, the focus (*Equipping in detail*). |
| `0x1998A8` | `fe_charequip_child_news` | read | After the buy popup: the item bought, the lists refreshed. |
| `0x199970`–`0x199A70` (2) | — | skim | Its update (`loading text`) and input. |
| `0x199C60` | `fe_charequip_event` | read | Folders, buy, equip, back. |
| `0x199F58`–`0x19A790` (10) | — | skim | Its `+0xA4` and the list helpers. |
| `0x19A7D0` | `fe_charequip_help` | read | The help lines. |
| `0x19A9F0`–`0x19BD80` (18) | — | skim | The shop's helpers: lists, categories (`kT_FECategories`, `kT_FEEmpty`), points, preview. |
| `0x19BEB8` | `fe_charequip_buy` | read | `bolt_unlock(…, item, 1)`: bought, the money left. |
| `0x19BF20`–`0x19CD70` (15) | — | skim | More helpers: putting an item on (`0x19BF20`), the buy popup (`0x19C820`). |
| `0x19CE28`–`0x1A0390` (50) | — | skim | The outfit cache (`BoltFileIndexManager`, `UncompressedData`) and the rider views (`AnimModel`, `RiderAnim`, bones). |
| `0x1A03F8`–`0x1A0500` (4) | — | skim | The rider views: two built, loaded, released. |
| `0x1A0540` | `fe_views_set_character` | read | A player's view asked for a character. |
| `0x1A0570`–`0x1A0640` (5) | — | skim | The views' accessors, draw, tick. |
| `0x1A0680`–`0x1A0740` (4) | `fe_menumem_alloc`, `fe_menumem_free`, `fe_menumem_get`, `fe_menumem_set` | read | The menu memory: allocate, free, read, write. |
| `0x1A0758` | `fe_custom_new` | read | The flow object and the transition state. |
| `0x1A0800` | `fe_custom_event` | read | `whitefade`. |
| `0x1A0868` | `fe_flow_next` | read, ported | The next state (table above). |
| `0x1A16F8` | `fe_flow_back` | read, ported | The state back. |
| `0x1A1CF0`–`0x1A1D08` (2) | `fe_custom_set_pads`, `fe_custom_pads` | read | A player's pad mask, set and read. |
| `0x1A1D20` | `femodule_new` | read | The FEModule. |
| `0x1A1D88` | — | skim | Its destroy. |
| `0x1A1DF8` | `femodule_enter` | read | The first time, mode 0, the first state. |
| `0x1A1EF8` | `femodule_load` | read | The front end's resources. |
| `0x1A2160` | `femodule_may_leave` | read | Stops the movies. |
| `0x1A21C8` | `femodule_leave` | read | Releases them. |
| `0x1A2240` | `femodule_draw` | read | The movie, or 3D then the menus; the audio's tick. |
| `0x1A27D8` | `femodule_tick` | read | The movies, the engine, the views, the async loader. |
| `0x1A2B38`–`0x1A2BF8` (2) | — | skim | The rider anims loaded (`data/char/anm.big`) and released. |
| `0x1A2C78` | `femodule_first_state` | read | Background; title, lodge or relogin. |
| `0x1F7328` | `ov_lodge_yesno_event` | read | An overlay's yes/no: Yes (`+0x18` 0) sets the front end's resume to the lodge (39) and `race_leave(…, 0)`; 1 or Back closes it. |
| `0x1A2E58`–`0x1A2FA8` (4) | — | skim | `FEUISound` and `OVUISound`. |
| `0x1A3088`–`0x1A3198` (4) | — | skim | The multiplayer select (`86sel_multi`, never built). |
| `0x1A3250` | `fe_mpcircuit_new` | read | The multiplayer circuit (id 23). |
| `0x1A3290`–`0x1A3340` (3) | — | skim | Its setup (`108cct_select`), start, objects. |
| `0x1A33D8` | `fe_mpcircuit_event` | read | The list's moves, select, back. |
| `0x1A34D8`–`0x1A34F0` (3) | — | skim | Small helpers. |
| `0x1A35C8`, `0x1A3620`, `0x1A3830` | — | skim | The map graphics' bigfile open and closed (`data/ui/mapgfx.big`); a third request. |
| `0x1A36D0` | `fe_async_release_all` | read, ported | The five slots released. |
| `0x1A3720`, `0x1A37A0` | `fe_async_request`, `fe_async_request_indexed` | read, ported | A file asked of a slot (*The front end's async loader*). |
| `0x1A38F8` | `fe_async_release` | read, ported | A slot given back; a loaded texture kept 14 frames. |
| `0x1A39F8`, `0x1A3A10` | `fe_async_state`, `fe_async_set_state` | read, ported | A slot's state (`+0x114`). |
| `0x1A3C28` | `fe_async_free_slot` | read, ported | The first idle slot. |
| `0x1A3A28` | `fe_async_tick` | read | The five texture slots. |
| `0x1A3C28`–`0x1A3C88` (2) | — | skim | Its other helpers. |
| `0x1A3D10` | `fe_async_start_load` | read | A slot's read starts. |
| `0x1A3E00`–`0x1A5048` (23) | — | skim | EA Messenger (`cFEStateNetMessenger`, `279EAMessenger`): find a player, buddies, messages. |
| `0x1A5160`–`0x1A5838` (7) | — | skim | A scroll widget (`ScrollVector`, `ScrollButton`). |
| `0x1A58D0`–`0x1A73C8` (13) | — | skim | The buddy list (`playerMenu`, buddies' names, locations, icons). |
| `0x1A77D8`–`0x1A7E10` (11) | — | skim | The read message popup (`cFEStateReadMessagePopup`, `282ReadPrivateMessage`). |
| `0x1A7F10`–`0x1A8410` (4) | — | skim | The private message object (`cPrivateMessage`). |
| `0x1A8538` | `fe_online_state_new` | read | The online states' base. |
| `0x1A8608` | — | skim | The base's destroy. |
| `0x1A8720` | `fe_set_online` | read | The online flag (gp−0x1680); leaving online shuts the session down. |
| `0x1A87A0`–`0x1A8BC0` (10) | — | skim | The base's methods and helpers: the help popup (`cFEStateNetHelpPopup`), `TransitionOut`. |
| `0x1A8E78` | `fe_online_message` | read | Messages from the network: lobby, online main menu, errors. |
| `0x1A8FD0`–`0x1A9748` (15) | — | skim | More helpers: errors, going to the login, the network setup, the chat room, the online character select, labels. |
| `0x1A97F0` | `fe_online_child_news` | read | A child's result moves the state on. |
| `0x1A98C8`–`0x1A9BF8` (8) | — | skim | More shared helpers. |
| `0x1A9C88` | `fe_online_popup` | read | The state's popup, built once. |
| `0x1A9CF8` | — | skim | The account errors' popups. |
| `0x1AA9E8`–`0x1AB408` (9) | — | skim | Message and challenge icons, connection quality (`quality%d%c`), network errors. |
| `0x1AB4B0`–`0x1ABF10` (6) | — | skim | The challenge and message popups (`cFEStateReadMessagePopup`, `cFEStateChallengeReceivedPopup`, `cFEStateChallengePopup`). |
| `0x1ABFA8`–`0x1ABFE0` (2) | — | skim | A blank online state. |
| `0x1AC048`–`0x1ACF30` (19) | — | skim | Using an existing account (`cFEUseExistingAccount`, `204use_existing_account`). |
| `0x1AD168`–`0x1ADC68` (13) | — | skim | Selecting a persona (`cFEStateSelectPersona`, `220select_persona`). |
| `0x1ADE08`–`0x1AFDC0` (22) | — | skim | Setting up a challenge (`cFEStateChallengePopup`, `240challenge_popup`). |
| `0x1AFE40`–`0x1B0F60` (16) | — | skim | A challenge received (`cFEStateChallengeReceivedPopup`, `241challenge_received_popup`). |
| `0x1B0F98`–`0x1B1F50` (16) | — | skim | The online character select (`cFEStateOnlineCharacterSelect`, `245online_char_select`). |
| `0x1B1FC0`–`0x1B3D58` (25) | — | skim | The chat room (`cFEStateChatRoom`, `235chat_room`). |
| `0x1B3FB0`–`0x1B60F0` (30) | — | skim | The network setup (`cFEStateNetConfig`, `200net_config`). |
| `0x1B62D0`–`0x1B6AD8` (9) | — | skim | DNAS authentication (`205AuthenticatingDNAS`). |
| `0x1B6B00`–`0x1B6EF0` (8) | — | skim | A DNAS error (`cFEStateAuthDNASError`, `207DNASerror`). |
| `0x1B6F18`–`0x1B88D8` (25) | — | skim | The EA account on the memory card (`cFEStateNetAccountMem`). |
| `0x1B8938`–`0x1B8AE8` (5) | — | skim | Creating an account, step 1 (`cFEStateCreateStep1`, `210create_step1`). |

### The map object (ui-screens2)

Read 2026-10-10 for the front end's map (*The event select*); what only the other modes (the pause menu's transport) run is noted, not ported. Ported in `ssx3_hud::eventselect`.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x200700` | — | read | Constructor: in modes 2 and up the peak gp−0xB4C from the race's event. |
| `0x200748` | `map_setup` | read, ported | Setup (*The event select*). |
| `0x200A18` | — | read, ported | `+0x94`: `SP_PeakList` on item 2 (mode < 2) or 2 − the race's peak. |
| `0x200AB8` | `map_transition_in` | read, ported | Transition in: on entering again, the level, the lists, the event's details, the info flag. |
| `0x200B08`, `0x200B38` | —, `map_exit` | read, ported | Start (the level; overlay music) and exit (the state's `+0x2C`, after its end: the async slot released; modes 1, 3, 4 `0x20D1D8`; the music stopped). |
| `0x200B98` | — | skim | An event's medal into `+0x140` (`reward_medal`, `0x158980`): the other modes' boxes. |
| `0x200D48` | `map_event_shut` | read, ported | `(map, type, peak)`: an event shut by the career, never in modes 0 and 1; else for player 0's character (`rider_character(0)`) by type: 4 `career_challenge_locked(…, peak, 1)`, 5 the same with 0, 6–11 `career_peak_challenge_locked(…, type)`; any other open. |
| `0x1464D0` | `career_challenge_locked` | read | `(…, profile, character, peak, time)`: a bit of the character's flags (`+0x278`, [backend.md](backend.md)): the rival time challenge (time 1) bit 6 + the peak, the rival points challenge (0) bit 9 + the peak; past peak 2, 0. A new career sets them all (`charsave_reset`'s bits 6–19), so both rival challenges start shut on the transport map. |
| `0x146A70` | `career_peak_challenge_locked` | read | `(…, profile, character, type)`: the peak challenges' (types 6–11) bits 14–19 of the same word; other types 0. |
| `0x200E30` | `map_fill` | read, ported | Fills the lists. |
| `0x201768`, `0x201798` | — | read, ported | The modes open; the peaks open. |
| `0x2018B0` | — | read, ported | Done: `+0x2F0` 1, `+0x2DC` 0, `MapPic` hidden. |
| `0x2018F0` | `map_event` | read, ported (but the peaks' popup) | The events, every mode (*The transport map*, below). |
| `0x202780`, `0x2027B0`, `0x2027B8` | — | read, ported | The menus' question; input (0); after input. |
| `0x202870` | `map_update` | read, ported | Update: the picture's fade (0.1 a tick, gp−0x5530) and colour, outlines, indicators, `you are here`; the slot's texture taken into `MapPic` (`+0x78`, `+0x7C` cleared) once loaded. |
| `0x202B20` | `map_titles` | read, ported | The titles and groups by level. |
| `0x2030E8` | `map_show_level` | read, ported | A level shown. |
| `0x2039D8` | `map_ask_picture` | read, ported | The picture asked of the async loader (level 0 `|map_mtn`, levels 1 and 2 `|map_peakA`–`C`) unless already asked (`+0x2D4`): the slot released first, `+0x2DC` cleared. Called by the setup and by `map_event` after a peak or a mode is chosen and after Back from level 1 (not after Back from level 2), and after the info page's toggle (modes 2 and up). |
| `0x203AA0` | `map_popup_show` | read, ported | The confirm popup (*The transport map*, below). |
| `0x203D00` | — | read, ported | The info flag and `maptab text`. |
| `0x203D88` | `map_peak_list_details` | read (modes 0, 1), ported | The peak list's details; modes 2 and up: the mountain's and the peak's goals, skimmed. |
| `0x2003D0` | `map_entry` | read, ported | An entry by peak, item and mode. |
| `0x205038` | — | skim | A medal's name (`kT_CMNPlatinum`, `kT_CMNGold`, `kT_CMNSilver`, …). |
| `0x2050E0` | `map_peak_details` | read (modes 0, 1), ported | A peak's details; the goals' page skimmed. |
| `0x2066D8` | `map_light_paths` | read, ported | The paths lit. |
| `0x207478` | `map_event_details` | read, ported (new career) | The event's details; the jump table `0x471400`. |
| `0x208420`, `0x208480` | — | read, ported | The focused and unfocused colours. |

**The map over a race** (overlay 0x21, read 2026-10-11 for Next Event, mode 1; ported, `ssx3_hud::overlay`'s `Kind::Map`): `ov_open(0x21)` makes a 0x390-byte state, vtable `0x473038`, and runs the map object's constructor (`0x200700`) at its `+0x9C`. Its methods wrap the map object's: `+0x24` `ov_map_setup` (`0x2084E0`: the screen `Map` (in `OV.LUI`; `femap_template` is the front end's alone) with thread 0 as `+0x40`, `ov_enter_hide_hud`, `map_setup`, whose modes 1, 3 and 4 add the PDA resident, `0x20D158`), `+0x2C` `0x2085D0` (`map_exit`, which in modes 1, 3, 4 removes the PDA, `0x20D1D8`; then `ov_exit`), `+0x34` `0x2085A0` (`uistate_start`, then `0x200B08`), `+0x3C` `0x208580` (`map_transition_in`), `+0x44` `0x208680` (`0x2027B0`), `+0x4C` `0x2086A0` (`0x2027B8`), `+0x64` `ov_map_update` (`0x2086C0`: `ov_update`, then `map_update`), `+0x94` `0x208560` (`0x200A18`), `+0x9C` `ov_map_event` (`0x208600`: `map_event`; on 1, `uistack_close_top(…, 1)` and the state's phase put at 7 at once), `+0xA4` `0x208658` (`0x202780`). The front end's async loader is ticked by `gamemodule_tick` too (`fe_async_tick` at `0x230E50`), so the map's picture loads over the race. **Next Event** (the standings' option 3, `ov_after_close`): gp−0xB5C = 1 and `ov_open(0x21)`; at level 2 an open event is written into NewRace (the rules cleared when the kind changes) and `race_leave(…, 1)`: PreGameLoad, cGameLoadScreen and that race; Back at level 0 closes the map, and the standings, closed but kept, are set up again (their first screen, still on Next Event, takes the input: [ui.md](ui.md), *The stack's phases precisely*).

**The transport map** (modes 2–4, read 2026-10-11; ported in `ssx3_hud::eventselect` and `ssx3_hud::flow`). The same overlay 0x21, opened by the free ride pause menu's Transport (mode 2, `ov_pause_event` sets gp−0xB5C) and by state 14 with parameter 2 after an event's results (mode 3 after free ride on an event past 16, else 4; [gameflow.md](gameflow.md)). In modes 2 and up the constructor puts the peak at the race's event's, the setup lists the peak list's details (`0x203D88`), free ride's mode is open, and the events the career shuts are shut (`map_event_shut`: on a new career the rival challenges and the peak challenges). **`map_event` in modes 2 and up**: at the peaks, peaks 2 and 3 ask `player_event_new(…, 0, 0xF or 0x10)`, and when it says yes the popup comes up about the peak (the entry `0x478E88` for peak 2, `0x478978` + 2 × 0x360 for peak 3: the transport to the new peak; not ported, as `player_event_new` isn't); at the events, an open event raises **the confirm popup** about its entry (`+0x260` = `map_entry`, the info page off, sound 6), a shut one is refused (4). **The popup** (`map_popup_show`): `ConfirmPopup` shown, `ConfirmMenu` on Yes, `Popup1` hidden and `Popup2` shown, `maptab` hidden, `P2_TransportNow` `kT_OVRCMNGoPeakNow` at the peaks else `kT_MAPTransArea`, `ConfirmMenu_No_x` hidden, then with `+0x2D0` at 1 Yes `kT_BTNOK` and No hidden and passed over, else (always: nothing sets `+0x2D0` but the setup's −1) Yes `kT_CMNYes` and No shown; `map_show_level` with it up hides `Locks` and shows only `ConfirmMenu`, active. Its items' focus colours them (open) and shows the focused one's `ConfirmMenu_<Yes|No>_x`, `_a`, `_na`, hiding the other's. **No** (or Back) puts it away (the level shown again with its title). **Yes** (sound 6): NewRace's kind and type the entry's for the challenges (kinds 5, 6; `gamemode_select` with the type), else kind 4 and type 12 when the kind isn't free ride; then in modes 3 and 4, with the GameModule in state 14, the state's `+0x08` = 1 and `+0x18` = the entry's event (and gp−0x1F34); in mode 2 gp−0x1F34 = the event, state 14 with parameter 1 asked (not at once) and the game-state word popped; gp−0x9F4 = 3; the map done (`0x2018B0`; not at the peaks), the overlay music's next event (`music_set_next_event`); it returns 0, so the map stays until gp−0x9F4 closes every overlay. **Back** at the peaks in mode 3: the state's `+0x08` = 1 and `+0x18` NewRace's event (stay where it is), the overlay music stopped, done (1); in mode 4 nothing (an event must be chosen); in modes 0–2 done. Square (7) toggles the info page in modes 2 and up (not ported: the goals' and the mountain's pages aren't).

