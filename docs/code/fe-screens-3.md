# Front-end screens, third quarter: `0x1BB318`–`0x1DE0C8`

The functions in the third quarter of the `ui-screens` area that [frontend-online.md](frontend-online.md) listed as skimmed (293 of them), read in full on 2026-10-12. Almost all belong to online play, whose servers are gone: the account creation's second step and the duplicate-name screen, the lobby and its create-room popup, the login type, the online agreement, quick matchup, SSX World, the quick messages, the server news and the lobby reconnect. The rest are shared pieces the offline game uses too: the help popup (`help_popup`), the memory card's confirm popup, the gallery kinds' small methods, the peak room's element events, the online debug menus, and a run of out-of-line constructors, destructors and accessors.

Conventions as in [ui.md](ui.md) and [fe-screens-1.md](fe-screens-1.md) (the state's vtable slots: `+0x0C` destroy, `+0x24` setup, `+0x3C` transition in, `+0x44` input, `+0x64` update, `+0x8C` a child's news, `+0x94` an object made, `+0x9C` an element event, `+0xA4` the menu's question, `+0xAC` a pair's question, `+0xCC` the help popup's lines, `+0xFC` a network event, `+0x104`, `+0x10C`). A dash in the name column means Ghidra has no function there (a method reached only through a vtable); the address is right.

## Common ground of the online states

- **Element events** (`+0x9C`, the event codes the menus send, [ui.md](ui.md) *Menus*): 1 focus, 2 focus lost, 4 `UISelect`, 5 `UINext` (chosen), 6 `UIPrevious` (back), 7 `UIOption` (Square), 8 `UIMisc` (Circle), 9 a list box's choice changed (`0x39A428` and the list box's own input send it), 0x0D the keyboard's text done.
- **`fe_online_help`** (`0x1A8950(state, element, code)`, second quarter): only on code 7 (Square) it builds the help popup (`cFEStateNetHelpPopup`, 0x140 bytes), sets its `+0x50` (pass network events up), lets the state fill it through its own `+0xCC`, and pushes it as a child. Every online state's element handler ends in it, so Square shows the help everywhere online.
- **`fe_online_show_popup`** (`0x1A9BF8(state, popup)`): pushes the state's popup (`fe_online_popup`) as a child unless it is already on top; if it is already open (`+0x2B8`), it is described again in place (`0x1C5E20`) with phase 5.
- **`fe_online_keyboard_key`** (`0x1A9188(state, field, title key, initial text, 0, id, max length)`): opens the keyboard (`+0x69C`) for a field, with its title and text; the keyboard's `+0x18` holds the id the state sees again when the text comes back (event 0x0D, text at keyboard `+0x74`). Key 0x4B enabled or 0x35 disabled on layer 2 is set per caller (`fe_keyboard_set_key_enabled`).
- **The popup's description** (popup `+0xBC`, [frontend-online.md](frontend-online.md) *The popup*) as these screens fill it: `+0xBC` the button count (0 none, a busy message; −1 a text field), `+0xC0`/`+0xC4` the message (type, value), `+0xC8`/`+0xCC` the title, `+0xD0`/`+0xD4` the field's label, `+0xD8`/`+0xDC` the field's initial text, `+0x14C` the pad glyphs' mode, `+0x150` the popup's id (the child's `+0x18` the state's child news switches on), `+0x154` run the parent's update underneath, `+0x164` back allowed, `+0x168` the default item (1 the first button), `+0x180` the field's maximum length.
- **The buddy server and the lobby**: "disconnect" in this doc is the same five steps each time: `BuddyMan` (gp+0x250) created if missing (`buddy_create`), connected if not online (`0x261188`, `0x2610F0`), the lobby disconnected if there is still no buddy object, the buddy server disconnected (`0x261130`), the lobby disconnected (`lobby_disconnect` on `LobbyMan`, gp−0xB0). [network.md](network.md) has both objects.
- Text flags met here: an element's vtable `+0x34` enabled, `+0x3C` active, `+0x44` passed over, `+0x4C` drawn (flag bits 3–6, [ui.md](ui.md)); `+0x5C` its colour (A, R, G, B); a text's `+0xCC` and a list box's `+0xC4` set "greyed while passed over" (text `+0x74` bit 4, list box `+0x74` bit 5: the draw then uses the greyed colour `+0x88` while the element is passed over; `0x3A02B0`, `ui_listbox_draw`).

## Account creation, step 2 (`211create_step2`): the helpers

The step's own methods (`0x1BA470`–`0x1BB2xx`) are in the second quarter; these are the helpers they call. The account record is `LobbyMan + 0x260` (the state's `+0x6D0` points at it): `+0x00` name, `+0x04` password, `+0x0C` e-mail, `+0x10` the parent's e-mail, `+0x28` month, `+0x2C` day, `+0x30` year, `+0x34` gender (0 male), `+0x38`, `+0x3C` the two yes/no choices of step 1, `+0x40` the legal agreement accepted. When submitted (`0x25B6F0`, the lobby's `acct` command) they become the fields `NAME`, `PASS`, the two flags as `Y`/`N`, `MAIL`, the parent's mail when set, `M`/`F`, the birth date.

- **Showing the record** in the list boxes (`LBMonth`, `LBDay`, `LBYear`, `LBGender`, `LBLegalYesNo`): each finds its list box and selects the choice whose value is the field (month, day, gender; legal as 0/1). The year is shown as text (`%d`) in choice 0 and the choice (year − 108) & 0xFF selected.
- **Filling the lists**: gender `kT_CMNMale` (0), `kT_CMNFemale` (1), Male selected when the argument is non-zero; months `kT_CMNJanuary`…`December` (1–12), January selected; the year list cleared, given 103 numeric choices (`0x39A428`: `+0x318` = 103, which also tells the state 9), its text and selection as above; days 1…n as `%d` where n is the month's length, the day clamped to it (and written back to the record), then selected. Each list gets flag bit 0 cleared and bit 7 (wraps) set, and is drawn.
- **Days in a month** (`net_days_in_month`): February 28, or 29 in a leap year (`net_is_leap_year`: divisible by 4 and not by 100 unless by 400); otherwise months after July are shifted by one and odd months have 31 days, even ones 30.
- **The e-mail check** (`net_email_valid`): valid when it contains an `@` and a `.` anywhere.
- **The age** (`net_create2_check_age(state, age)`): under 13, the popup `kT_POPUP211UnderAge` with OK (id 0x80D), refused; 13–17, a text-field popup titled and labelled `kT_POPUPParentEmail`, the message `kT_POPUP211Age13to17`, the field holding the parent's e-mail, at most 50 characters (id 0x821), refused for now; 18 and over, accepted. **The legal check** (`net_create2_check_legal`, also through `0x1BBAF0`): not accepted shows `kT_POPUP211AcceptLegal` with OK (0x80D). Both build and destroy a description on the stack that nothing uses.

## The duplicate name screen (`212create_duplicate`, `cFEStateSelectPersona` / account)

Reached from step 2 or from persona creation when the lobby says the name is taken; vtable `0x4680E0`, id 0x4F, `net_dupname_new(state, engine, mode)`: `+0x6D0` the mode (0 a persona name, else an account name), `+0x6D8` the account record (`LobbyMan + 0x260`), whose `+0x14`… hold up to four suggested names and `+0x24` their count.

- **Setup**: `212create_duplicate` with thread 0, the suggestions filled (`net_dupname_fill`: `SelectName0`–`3` given the suggested names and not passed over, the rest emptied and passed over).
- **Objects**: `SelectNew` is item 4; `TextTitle` (persona mode) `kT_TITLEDuplicateUser`, `StaticMenuName` (persona mode) `kT_212SuggestedUser`; `SelectName0`–`3` items 0–3.
- **Events**: **chosen** on `SelectNew` opens the keyboard titled `kT_TITLEDuplicateUser` (persona, 12 characters) or `kT_TITLEDuplicateAccount` (account, 16), key 0x4B enabled and 0x35 disabled; on a suggestion, persona mode submits it (`net_submit_persona`), account mode copies it into the record's name and submits the account (`net_submit_account`). **The keyboard's text**: persona mode submits it, account mode copies it into the name and submits. **Back**: account mode disconnects and opens the account memory card state (`cFEStateNetAccountMem`, 0xB10 bytes, `0x1B6F18(…, 0, 0, 0)`, id 0x832) as a child; persona mode goes to the persona select (`fe_persona_new`). Anything else goes to `fe_online_help`.
- **Submitting**: an account shows `kT_POPUP211Submitting` (no buttons, no back; id 0x820) and sends `acct`; a persona shorter than 3 characters shows `kT_POPUP220PersonaNameLength` with OK (0x814), else `kT_POPUP220SubmittingPersona` (0x815) and the lobby's `cper` (`0x25CEE0`).
- **Network events** (`+0xFC`): 0xCB (account made) the Yes/No popup `kT_POPUP211Congratulations2` (save the account?, id 0x81F, no back); 0xD4 the lobby reset (`0x260C38`) then the persona select; 0xD6 the persona select; 0x102 with the reason `dupl` closes the submitting popup (0x820 or 0x815) and refills the suggestions; anything else to the base (`fe_online_message`).
- **Child news**: 0x81F Yes → the account memory card state as a child (mode 1, with the name and password; id 0x82C); No or back → `kT_POPUP201Verify` with Cancel (0x80E) and the lobby's login with the new name and password (`LobbyMan+0x48`, `+0x4C`, `0x25C338`). 0x80E Cancel or back → disconnect and the account memory card state (mode 0, 0x832). 0x82C: its button 2 (0x11) sets `+0x6D4`, other answers clear it; when it closes, `+0x6D4` clear → Verify and login, set → the save question again (0x81F, default item 0).
- **Help**: `kT_HELP212DuplicatePersona` / `…AccountName` and their messages; lines `kT_HELPCmnChangeHighlight` (up/down), `kT_HELPCmnSelectHighlight` (Cross), `kT_HELPCmnPrevious` (Triangle).

## The lobby (`231lobby_menu`, `cFEStateLobbyMenu`)

0xB84 bytes, `net_lobby_new` (`0x1BCBA0`, vtable `0x46A438`, id 0x3C), opened by the network event 0xDC and from the online main menu. Rooms are grouped by level: four list boxes (`ListBoxBeginnerChannel`, `…VoiceChannel`, `…AdvancedChannel`, `…ExpertChannel`, `+0x708`…), each in a pair (`PairBeginner`, `PairVoice`, `PairAdvanced`, `PairExpert`, `+0x718`…, values 0–3) with an arrow (`ArrowBeginner`, `ArrowVoice`, `ArrowAdvanced`, `ArrowElite`, `+0x730`…, only Beginner's drawn at first) and a lock (`LockBeginner`…`LockElite`, `+0x740`…). A room's name on the server is `Level.Name`; the level part (before the first `.`) picks the list: `Beginner` (gp−0x1684), `Intermediate` (gp−0x1688, the voice list), `Advanced` (gp−0x168C), `Elite` (gp−0x1690); the list shows the part after it, with the room's index as its value. `MenuRoomMenus` (`+0x6D4`) is the level menu, `MenuPlayers` (`+0x6D0`; directions set, active, one item, runs down, no wrap) the player list: ten `TextPlayer0`–`9` (`+0x6D8`…) with `player up`/`player down` arrows (`+0x728`, `+0x72C`), `3inroom` (`+0x704`) the count `kT_231PlayersInRoom`, `TextVoiceChannel` `kT_231VoiceChannel`, `TextCreateRoom` (`+0x700`, value 4).

- **Setup**: the screen with thread 0, then the state's `+0xE4`. **Its `+0x104`**: buddy presence "in the lobby" (`0x262490(…, 1, 2, …)`), after connecting the buddy server if needed.
- **Transition in** (`net_lobby_trans_in`): the first call runs `+0x104`, clears `+0x760` and fills the rooms, the arrows and the Beginner room's players; a later call with `+0x760` set (the help was opened) fills the rooms again, puts the focused level's list back on its remembered choice (`+0x768`, held below the list's count), selects the level item (`+0x764`), its players and arrows. It always returns 0 (see *Open questions*).
- **Filling the rooms** (`net_lobby_fill_rooms`): the four lists cleared; each room of the lobby (`0x25EE48` the count, `0x25EE78` the name) split at the `.` and added to its level's list, not passed over; its lock drawn by the room's password flag (`0x25EEA8`) when that level's count reads 0; a list left with a count of 0 gets `kT_231NoAvailableRooms` (value −1) and is passed over; then each list keeps its selection (`net_lobby_keep_selection`: the remembered index `+0x750`+4n held below the count). **The four counts are never zeroed** (stack words, see the disassembly at `0x1BE228`–`0x1BE2B0`), so as compiled both the lock and the "no rooms" entry depend on what the stack held.
- **Focusing a level** (`net_lobby_focus_level(state, pair)`): the other levels' locks hidden; the focused one's lock by its selected room's password flag; with a room selected, `+0x774` the room, the players' window from 0, its players shown and asked for (`0x25D498`, the lobby's `peek`); with none, `3inroom` reads 0 and the player list is emptied and the peek sent with −1.
- **The players** (`net_lobby_fill_players`): none (−1): all ten rows hidden and passed over, the count 0; else the count (`0x25EED8`) into `3inroom` and the menu's item count, and the ten rows from the window start `+0x778` given the player names (`0x25EF08`) and the player's index as their value, shown, or hidden and passed over past the end. The arrows (`net_lobby_player_arrows`): up when the window doesn't start at 0, down when more than ten remain after it.
- **Element events**: chosen on `TextCreateRoom` opens the create-room popup (0x6E8 bytes, `net_createroom_new`, id 0x823); chosen on a level's pair enters that list's selected room (`net_lobby_join_index(state, room, 0)`); back goes to the online main menu (`net_mainmenu_new`, through `fe_online_go`); Square remembers the focused level and its list's choice (`+0x760` = 1) and shows the help; Circle opens EA Messenger (`0x1A9B90`, id 0x833) unless the state is busy (`+0x1C` & 6); a list's change (9) remembers its choice, resets the players' window, shows the lock and peeks at the room; the keyboard's text (0x0D, keyboard id 8) joins the remembered room by name with that password.
- **Joining** (`net_lobby_join_index`, `net_lobby_join_name`): the popup `kT_POPUP231EnteringRoom` (id 0x829, no buttons, no back); `+0x770` set when a non-empty password goes with it; the lobby's join by index (`0x25D528`) or by name (`0x25D588`); the room's name kept at `+0xB80`.
- **Creating** (`net_lobby_create_room(state, name, level, password)`): an empty name gives `kT_POPUP231UniqueRoom` with OK (0x824); else `kT_POPUP231SubmittingCreateRoom` (0x828) and the lobby's create (`0x25D7E8`, the password only when not empty).
- **Network events**: 0xDC or 0xE4 go to the chat room (`cFEStateChatRoom`, 0x73C bytes, `0x1B1FC0`); 0xDF (the room list) remembers the focused level's selected room name (`+0x76C`), refills the rooms and restores the lists' choices; 0xE0 (a room's players) shows them; 0x102 (an error) while busy with a popup: during the create (0x828) `filt` gives `kT_POPUPCMNProfanityRoom` (0x827), `dupl` `kT_POPUP231AlreadyExists` (0x826), `full` `kT_POPUP231MaxRooms` (0x825); during a join (0x829) `pass` without a password given asks for one (`kT_POPUP231RoomPassword` formatted with the room's name into `+0x780`, buttons `kT_POPUP231EnterPassword` and Cancel, id 0x82A), `full` or `urom` `kT_POPUP231InvalidRoom` (0x82B); everything else to the base.
- **Child news**: the create-room popup's OK (0x0F) creates the room with its name, level and password (`+0x6DC`, `+0x6E0`, `+0x6E4`); the password popup's first button opens the keyboard titled `kT_POPUP231EnterPassword` (id 8, 63 characters, key 0x35 off).
- **Questions** (`+0xA4`): the level menu's question 5 (after a focus) focuses that level; the player menu's question 4 (its first shown) moves the players' window there; always 0x101. **A pair's question** (`+0xAC`): 0x101 (it reads the pair's list count and drops it).
- **Help**: `kT_HELP231MainLobby`, `kT_HELP231LobbyMessage`; lines `kT_HELPCmnChangeHighlight` (up/down), `kT_HELPCmnToggleHighlight` (left/right), `kT_HELP231ScrollUserList` (the analogue stick, `actrl`), `kT_HELP231EnterRoom` (Cross), `kT_BTNEAMessenger` (Circle), `kT_HELPCmnPrevious` (Triangle).

## The create-room popup (`232CreateRoomPopup`, `cFEStateNetCreateRoomPopup`)

0x6E8 bytes, `net_createroom_new` (`0x1BE820`, vtable `0x46A328`, id 0x47): three strings, `+0x6DC` the name, `+0x6E0` the level, `+0x6E4` the password. Its objects: `LBChannelName` (`+0x6D8`) with `kT_POPUP232Beginner` (2), `kT_POPUP232Advanced` (1), `kT_POPUP232Elite` (0), `kT_POPUP232Voice` (3), the level preset to `Beginner`; `EnterRoomName` (`+0x6D0`) and `EnterPassword` (`+0x6D4`) emptied; `PairChannelName` 0, `PairRoomName` 1, `PairPassword` 2, `TextDone` 3. Events: chosen on the name or password opens the keyboard (`kT_POPUP231NewRoom` id 1, `kT_POPUP231AddPassword` id 2, eight characters, key 0x35 off); chosen on Done, when the name isn't empty (`net_createroom_check_name`: else `kT_POPUP231UniqueRoom`, OK, glyph mode 3, id 0x847), tells the parent 0x0F; back tells the parent 0x14; the level list's change sets the level string (value 2 `Beginner`, 1 `Advanced`, 0 `Elite`, 3 `Intermediate`); the keyboard's text goes into the name (id 1) or password (id 2) and its field. Network events go to the parent's `+0xC4`. Help: `kT_HELP232CreateRoom` and its message; change and toggle highlight, select, previous. Its update is the base's; its pair question 0x101.

## The login type (`201login_type`)

`net_logintype_new` (`0x1BEE78`, vtable `0x467FC8`, id 0x33): `+0x6D0` a message buffer, freed by its destroy. Objects: `TextUseAccount` (value 0) and `TextDelectAccount` (value 3) read "Use" / "Delete" and the name of the account on the memory card (`0x536160`, `%s %S` with `kT_CMNUse` / `kT_BTNDelete`); without a stored account they are greyed while passed over, passed over and hidden; `1rectangle`, `4rectangle` drawn only with one; `TextExistingAccount` 1, `TextCreateAccount` 2, both drawn.

- **Chosen**: 0 logs in with the stored account (the context's name and password, gp−0x848 `+0xC4`/`+0xC8`, `0x25B400`); 1 goes to "use another account" (`cFEUseExistingAccount`, `fe_useacct_new`); 2 to step 1 (`fe_create1_new(…, 1)`); 3 opens the account memory card state to delete (mode 3, id 0x82C) as a child.
- **Back**: a Yes/No popup (id 0x848, default item 1) whose message joins `kT_POPUPCMNDisconnecting` and `kT_POPUPCMNDisconnect` with `\\` between them (in `+0x6D0`; the key `kT_POPUPCMNDisconnect` alone if the buffer couldn't be had). **Circle** goes to the online agreement (`0x1C0460`, id 0x12). Other codes: help.
- **Network events**: 0xC8 shows `kT_POPUP201Verify` with Cancel (0x80E); 0xC9 logs in with the card's name and password (`0x536160`, `0x536171`); 0xD4 goes to the persona select; others to the base.
- **Child news**: 0x80E goes to the state's `+0x10C` (`net_logintype_verify_news`: Cancel or back disconnects); 0x82C, on its first button, re-runs the four objects' set-up (the stored account may have gone) and, when `Menu0000`'s focused item became passed over, selects item 1; 0x848 Yes sets `+0x6B0`, goes to the network configuration (`cFEStateNetConfig`, `fe_netcfg_new`) and, if it went, disconnects and has the connection watcher post a network error with reason 0 (`0x263418`).
- **Help**: `kT_HELP201SelectLoginType` and its message; change highlight, select, previous, `kT_HELPCmnMembershipAgreement` (Circle).
- `net_mainmenu_new` (`0x1BFC00`): the online main menu's constructor (vtable `0x46A988`, id 0x3B).

## The online agreement (`259Online_Agreement`, `cFEStateOnlineAgreement`)

0x6DC bytes (constructor `0x1C0460`, read), vtable `0x46A878`. Its `+0x18` (set by the caller) says where it leads.

- **Setup**: the screen with thread 0; the key list built (`net_agreement_keys`); `AgreementMenu` gets flag 8 (no move sound). **The keys**: the count `+0x6D4` = 178, an array at `+0x6D0` of the hashes of `kT_TOS000`…`kT_TOS115`, `kT_TOS115a`, 116–117, `kT_TOS117a`–`e`, 122–124, `kT_TOS124a`, `kT_TOS125`, `kT_TOS125a`, `b`, 126–128, `kT_TOS128a`–`e`, `kT_TOS129`, `kT_TOS130`, `kT_TOS130a`–`d`, 131–153, `kT_TOS153a`, `b`, 158–165: **179 keys into 178 slots**; the last word (`kT_TOS165`) lands one past the array and is never shown (the count stops at 178).
- **Transition in** (one call, done): `+0x104`; the slider `AgreementSlider` given `ChatUpArrow` (`+0x7C`), `ChatDownArrow` (`+0x80`), `slideroutline2` (`+0x84`) and the names `top arrow` / `bot arrow` (`+0x8C`, `+0xA5`, up to 24 characters; the second copied twice); `AgTextScroll`'s scroll bar (`+0xB8`) set to the slider, its directions set to the right stick (`0x3A0E60(…, 1)`), active; the slider drawn. **Object made**: the slider takes input (flag bit 0).
- **Update**: while fewer than 178 keys are in, one more key per tick is added to the scrolling text (`ui_scrolltext_set_id`), then the base update. So the text grows over three seconds.
- **Events**: chosen or back go on by `+0x18`: 0x12 the login type, 0x14 step 1 (`fe_create1_new(…, 1)`), 0x15 step 1 (mode 0), 0x16 step 2, anything else SSX World; other codes help. **Question**: 9 (Circle) the thread alone (0x100), else 0x101. Network events: the base. Help: `kT_HELP259MembershipAgreement` and its message, `kT_HELP259ScrollAgreement` (the stick), previous.

## Quick matchup (`233QuickPlayPopup`)

`net_quickmatch_new` (`0x1C0F88`, vtable `0x46A768`, id 0x48). Setup: the screen with thread 0, the race rules and cheats (`0x5302B8`, 32 bytes) cleared. Objects (all drawn): `TextOK` (`+0x6F4`, greyed while passed over); five on/off list boxes `LBRanked`, `LBRace`, `LBBigAir`, `LBSuperpipe`, `LBSlopeStyle` (`+0x70C`…, `fe_listbox_on_off`, greyed while passed over); `StaticRanked`… (`+0x6F8`…, greyed while passed over); `RankedPair`… (`+0x720`…); `TextSearching` (`+0x6E4`) hidden.

- **Chosen on OK** while idle: `+0x6F0` cleared, searching (`+0x6EC` = 1), `Txt_Options` and `ps2Square` hidden; the session flag `0x534534` = Ranked's value; the network interface committed (`net_commit`); the race's AI off (`newrace_set_ai(…, 0)`); the five values into `+0x6D0`–`+0x6E0` and the lobby's quick match asked with them and the pad mask (`0x25EB48`); `TextSearching` shown, OK relabelled `kT_BTNCancel`, a 30-tick counter (`+0x6E8`) started, every item passed over (`net_quickmatch_pass_over(…, 1)`). **Chosen while searching**, or **back while searching**: `TextSearching` reads `kT_233AbortingQuickmatch`, OK passed over, and the lobby's abort (`0x25EC00`). **Back while idle**: the options shown and the parent told 0x14. **Square** only while idle: help.
- **Update**: while searching, the counter runs down and restarts at 30 (nothing reads it); then the base update.
- **Network events**: 0xE6 marks a timeout (`+0x6F0`); 0xEF ignored; 0xE7 (the search ended): without the mark searching stops and the parent hears 0x14, with it `kT_POPUP233QuickMatchTimeout` with OK (glyph mode 6, id 0x82F); 0xF3 goes to the online character select (`fe_onlinechar_new`); 0x10C and 0x112 close the children and run `fe_online_challenge_failed`; others the base.
- **Child news**: the timeout popup closed (OK or back): searching off, `TextSearching` hidden, the options shown, OK relabelled `kT_BTNOK`, every item usable again. **Questions**: the menu's 9 the thread alone, else 0x101; a pair's 0x101.
- **Help**: `kT_HELP233QuickMatchup` and its message; change, toggle, select, previous.

## SSX World (`234SSXWorld`)

`net_ssxworld_new` (`0x1C1C98`, vtable `0x46A658`, id 0x4A). Setup: the screen with thread 0; when the lobby isn't connected (`LobbyMan`'s first word 0) `fe_online_disconnected`. Items: `TextServerNews` 0, `TextQuickMessages` 1, `TextOnline Agreement` 2, `TextOptions` 3. Focus colours the item white (1, 1, 1, 1), focus lost black (A 1). Chosen: 0 the news (`cFEStateNetNews`, `0x1C5060`), 1 the quick messages (`net_quickmsg_new`), 2 the agreement (`0x1C0460`, `+0x18` = 0x13, so it comes back here), 3 the options (`FEOptions`, `fe_options_new(…, 0)`, pushed on the stack with phase 1) unless busy. Back: the online main menu. Circle: EA Messenger (`fe_online_open_messenger`) unless busy. Help: `kT_HELP234SSXWorld` and its message; change, select, `kT_BTNEAMessenger`, previous.

## The quick messages (`206QuickMessages`)

`net_quickmsg_new` (`0x1C2140`, vtable `0x46A548`, id 0x4B); `+0x6D0` the messages changed (cleared at setup). Objects: `username` emptied and drawn; `Menu` takes input; `message00`–`message09` (`+0x6D4`…) emptied, drawn, their index as value. The transition in (first call) fills the ten rows (`net_quickmsg_row`): `Q<n>: ` (n from 1) followed by the player's own text (`quick_message`) or, without one, the localised default (`quick_message_hash`), fitted to the row (`fe_text_fit_ellipsis`).

- **`fe_text_fit_ellipsis`** (`0x1C25C0(state, text element, string)`): the element's box and its font's scale (the font's base scale × the element's, into the font's `+0x38`/`+0x3C`); `...` and the string measured (`font_measure`); while the box's width less the width of `...` is below the string's width, the last character goes; a string that was cut gets `...` appended. Unlike the popup's `fe_text_fit_entry` there is no 1-pixel margin, and a string that fits but ends within the width of `...` of the edge is cut too.
- **Events**: `UISelect` (4) asks `kT_POPUP206CheckResetMessages`, Yes/No, default item 1 (0x83B); chosen on a row opens the keyboard titled `kT_POPUP206EditQuickMessage` with the current text (id the row, 63 characters, key 0x4B on); the keyboard's text (`net_quickmsg_typed`): empty shows `kT_POPUP206EmptyMessages` with OK (0x83C) and resets that message to its default (`quick_message_default`), else copies the text into the options' message (`0x535017` + 64 × row); either way the changed flag is set, **the options are committed at once** (the Option interface's `+0x0C`, `options_commit`) and the row redrawn. Back: unchanged, SSX World; changed, `kT_POPUP206SaveQuickMessage` Yes/No, default 0 (0x83A). Circle: EA Messenger unless busy. Others: help.
- **Child news**: 0x83B Yes resets all ten (`quick_messages_default`), sets the flag, commits and redraws; 0x83A Yes goes to the device select to save (`fe_devselect_new(…, 2, 1, 1)`), No to SSX World (the edits stay in the live options, unsaved).
- **Help**: `kT_HELP206QuickMessages` and its message; change, `kT_HELP206EnterMessage` (Cross), previous, `kT_206ResetMessages` (Select).

## The stats screen's lists and the server news

- `net_stats_show_lists(state, on)` (`0x1C4580`): `Txt_event`, `EventsMenu`, `EventList`, `txt_Course`, `CoursesMenu`, `CourseList`, `coursebox`, `eventbox` drawn or hidden; when hidden, `event_hl` and `course_hl` hidden too.
- **The news** (`252News`, vtable `0x467DA8`, id 0x43; `0x1C5060`; `0x1C50A0` is an out-of-line copy with no engine and no id, uncalled): setup loads the screen with thread 0 and asks the lobby for the news (`0x25DDF0(…, 1)`); `+0x104` sets the buddy presence (1, 4); the transition in wires `NewsSlider` to `TextScroll_News` exactly as the agreement does (without the stick setting) and returns 0; `NewsMenu` is active. **The news arrives** as network event 0xE2: its text (the event's `+0x08`) copied, each line feed followed by another becomes two carriage returns (a paragraph), any other line feed a space, and the result set as the scrolling text (`0x3A1548`). Back: SSX World; chosen does nothing; Circle: EA Messenger unless busy; others help. Question: 4 (`UISelect`) nothing, else 0x101. Help: `kT_HELP252ServerNews` and its message, `kT_HELP252ScrollNews` (up/down), previous, EA Messenger.

## The gallery kinds' small methods

The five kinds of [frontend-online.md](frontend-online.md) *The reward gallery* (posters, cards, art, videos, toys) each have, at their vtable's `+0xCC`–`+0xEC`: the icon file (`data/char/rwrdps2.big|` `poster_icon.ssh`, `tradingcard_icon.ssh`, `gallery_icon.ssh`, `video_icon.ssh`, `toy_icon.ssh`), the owned icon (the image named by the first four characters of the record's code at `+0x08`, `fe_gallery_icon_by_name`), the base default `0x1DFAF0`, the list (the Reward interface's count for the kind, the reward table's records of 16 bytes from its `+0x14` posters, `+0x18` cards, `+0x1C` art, `+0x24` videos, `+0x20` toys; each record's address into `+0xA28`…, the count at `+0x68`, the table at `+0xA24`) and the reset (count and table 0, the slots cleared). The slots each kind has room for: posters 43, cards 116, art 100, videos 2, toys 28.

## The peak room's element events

`fe_peakroom_event` (`0x1D3CC8`) agrees with [frontend-online.md](frontend-online.md) *The trophy rooms* (ported): focus on a path shows its help line (`0x1D3F10`) and goals; chosen, when the path is done (`reward_path_done(slot +0x44, character +0xDC, peak +0xE0, path)`), builds the next state through the factory's `+0x24` with `peak << 16 | path` and replaces the room; back hides the four trophies (`+0x48`…), builds the factory's `+0x2C` state with the same argument and replaces the room when there is one.

## The lobby reconnect (`248lobby_reconnect`)

Derived from the login type (vtable `0x467C90`, its update, element events and help are the login type's). Setup: `248lobby_reconnect` with thread 0; `TextReconnecting` reads `kT_POPUPCMNReconnecting`. Network events: 0xC9 logs in again (`0x25C338`); 0xD4 picks the persona again (`0x25CA78` with `LobbyMan+0x80`); 0x101 goes to the online main menu; 0x111 rejoins the game (`0x25FA78` with the session flag, host / not host, `0x534860`, `0x53490C`); others the login type's. Child news: id 0x102 goes to `fe_online_news_83d`, others to the login type's. Its `+0x10C`: a popup closed with its first button or back closes every child, flags the first active state (bit 7), posts a network error (reason 0) and goes to the network configuration.

## The memory card's confirm popup

`fe_memcard_show_dialog` (`0x1D8578`, the memory card base's `+0x124`, in its vtable and six derived ones): unless the current client's step (gp−0x10C8, `+0x19C`) is 0x16, the pending manager message `+0x210` is dropped; the first time it builds the confirm popup (0xBFC bytes, `cFEPopupConfirm`) on the client's engine with the client as its owner and pushes it as this state's child (kept at `+0x218`), later times describe it again through its `+0xE4`; at step 1 (overwrite) the default item is set to 1. **`fe_confirmpopup_describe`** (`0x1D9AC8(popup, message, single, none, glyph mode, run parent)`): Yes/No, the glyph mode, no back, the message copied (a null one as empty) into `+0x360` and set as a wide string; mode `+0xBF8`: with `none` set 0 (no buttons, the parent's update running), else with `single` 1 (one button), else 2 (two). Its other methods: `+0xCC` the default item (`fe_confirmpopup_set_default`), `+0xD4` a button's label (`fe_confirmpopup_set_button(popup, wide string, n)`: button 0 at `+0x9A0`, button 1 at `+0xA68` only in mode 2 or 3, any other n makes three buttons, mode 3, the third at `+0xB30`), `+0xDC` the message when it isn't empty (`fe_confirmpopup_set_message`); each lays out again when open.

## The help popup (`help_popup`, `cFEStateNetHelpPopup`)

`fe_helppopup_new` (`0x1D9D90`, 0x140 bytes, vtable `0x46A258`, id 0x4C): `+0x4C`, `+0x50` 0, then cleared (`fe_helppopup_clear`): `+0x48` the line count, `+0x54` the title key, `+0x58`–`+0x60` up to three message keys, `+0x64` the bottom note's key, `+0x68`+4n seven line keys, `+0x84`+4n their icons (−1). Its fillers: `fe_helppopup_set_count`, `fe_helppopup_set_message(n, key)`, `fe_helppopup_set_line(n, key, icon)`. Built by `fe_online_help` and by the keyboard's input (`0x1CDDD4`, online only: gp−0x1680).

- **Objects**: `OnlineAccSetup` (title, `+0xA8`), `TopText` (`+0xAC`), `BottomNote` (`+0xB0`), all wrapping; the icons `xselect` 0, `ps2triangle` 1, `ps2circle` 2, `updownarrows` 3, `leftrightarrows` 4, `ps2r1` 5, `ps2l1` 6, `ps2sel` 7, `actrl` 8 (`+0xD0`…); `TextOption0`–`6` (`+0xB4`…).
- **Transition in** (the first call; always done): the title by key or empty; the message keys' localised strings joined into one buffer and wrapped into `TopText` (`fe_helppopup_message_text`), or empty; the bottom note by key or empty; the nine icons hidden; each line under the count shown with its key, its icon shown and **moved down by 22 px × the line's index** from where it stands (so an icon used twice moves twice); lines past the count hidden.
- **Update**: **closes itself as soon as neither pad holds `UIOptionHeld`** (action 0x99): the help shows while Square is held. Input: always taken. Back (event 6) closes it. Network events (`+0xC4`) go up to the parent's `+0xC4` when `+0x50` is set.

## The online debug menus

English-only menus for online testing, built with the debug menu kit ([network.md](network.md) *MenuSys*) by the debug front end's lobby menu (`0x17D308`, `0x17D760`, `0x17DB88`; [frontend.md](frontend.md)). Each is a menu with its vtable at `+0x12C` and the owner at `+0x130`; the kit's input (`0x2CA9E8`) calls the menu's `+0x1C` with the chosen item, and these `+0x1C` methods (each returns 0, the menu stays) call the lobby menu's handlers:

| Menu | Items | Chosen |
|---|---|---|
| `Create Account` | title, gap 10, `Login Name:`, `Password:` (15 characters each, preset from the context's name and password), an action named by the caller, `Cancel` | `0x17E0A0(owner, name, password)` |
| `Login` (its title also reads `Create Account`) | the same | `0x17E188(owner, name, password)` |
| `Login Method` | title, gap, the two above as submenus | the kit's default |
| `Create Persona` | title, gap 14, `Persona Name:`, `Create` | `0x17E230(owner, name)` |
| `Delete Persona` | title, gap, four blank actions | `0x17E298(owner, index)` |
| `Select Persona` | title, gap, four blank actions, the two above as submenus | `0x17E300(owner, index)` |
| `Select Room` | title, gap, twelve blank actions | a room (index ≥ 0): `0x17E368(owner, index)` |
| `Room Occupants` | title, gap, 24 blank actions, `Chat` (id −2) | `Chat`: `0x17E428(second owner, −2)`; a player: `0x17E3D8(owner, index)` |
| `Chat Menu` | title, gap, `Enter Chat:`, fourteen canned lines (`0x4679B0`) | `0x17E488(owner, the line's text)` |
| `You've been Challenged!` | three titles (`by`, the name), gap, `Accept` (0), `Decline` (1) | `0x17E500(owner, 0)`, `0x17E560(second owner, 1)` |
| `Abort` | one action | `0x17E5C8(owner)` |

Their fill functions: the personas (`LobbyMan+0x6C` the count, `+0x70` the names) into the select menu's four items (shown with their index, the rest hidden), the delete menu given every persona after the first, the delete submenu shown with more than one and the create submenu with fewer than four; the rooms (`0x25EE48`/`0x25EE78`, twelve at most) or `Receiving Room List...` (id −1); the occupants (`0x25EED8`/`0x25EF08`, 24 at most) or `No users in room...`. Their destructors destroy each item (`dbgitem_destroy`, or the item's own `+0x0C` for the blank actions) and then the menu (`0x2CA7A8`).

## The rest

- `fe2_static_init` (`0x1DBCE0(construct, priority)`): at priority 0xFFFF, constructing, fills the module's colour records at `0x4C5D28`–`0x4C6244` (A, R, G, B floats, mostly 1 or 0, some 0.5, some from the gp words −0x58F4…−0x57B4; `0x4C6188` white and `0x4C6198` black are the popup's) and a table of 15 two-byte codes at gp+0x1D90 (`0x000`, `0x101` … `0xD0D`, then −1); destructing, frees gp+0x1E10 (`fe_menumem_free`).
- `std_list_clear` (`0x1DB760`): frees every node of a circular list and leaves it empty (the online state's destroy `0x1A8608`, the lobby's `0x259350`).
- Text printing helpers (debug menu draws, `0x17C668`, `0x17E638`, `0x1F1888`, `0x21FD80`): `0x1DC9D8` formats and draws (`0x391798`); `0x1DCA18` the same at a scale (the font's base scale × x, y, restored after); `0x1DCA88` formatted and centred (`0x392548` → `font_draw_centred`); `0x1DCAC8` formatted through `0x392690` (→ `0x3925B0`).
- FEModule pieces: `0x1DC948` the mode base's deleting destructor (vtable `0x46D5B0`); `0x1DC988` another base's (`0x46D588`); `0x1DC978`, `0x1DC980` empty methods (the module bases' `+0x1C`, `+0x24`); `0x1DCB08` the camera view part's destructor (vtable `0x45B4D0` at `+0x90`); `0x1DCBB8`, `0x1DCBD8` the rider views' `rider_views_nth` / `rider_views_get` on `+0xB0` (uncalled); `0x1DCD48` the debug front end module's destructor (`0x17AC50` on `+0x8C10`, vtable `0x46D588`).
- `0x1DCB38`: destroys an object of three strings with its vtable at `+0x0C` (`0x46D500`; made by `0x1A7F10`, `0x1A7FB0`).
- The strings base (vtable `0x46D488`, the locale's parent): `0x1DCC20` destroy (vtable at `+0x04`), `0x1DCC50` its `+0x14` (byte 0 the mode, word bit 27 set when the mode is 2; the locale's `+0x14` too), `0x1DCC80` `+0x1C` (byte 1 the language), `0x1DCCA0` `+0x24` (finds nothing: 0), `0x1DCC88` its construction (byte 0's low five bits cleared; from `fe_locale_new`).
- `0x1DCCC0`, `0x1DCCF0`: the engine's custom object's destructor (vtable `0x46D450` at `+0x04`, then `0x46D968`) and its empty `+0x14`.
- `FEUIInput` (vtable `0x46CE10`): `0x1DCD40` `+0x13C` stores word `+0x00`; `0x1DD5A8`, `0x1DD5B0`, `0x1DD5B8` `+0x14C`, `+0x154`, `+0x15C` read words `+0x0C`, `+0x10`, `+0x14`; `0x1DD578` its destructor (vtable `0x46D7E8` at `+0x08`).
- `0x1DD5C8`: a 16-bit flag word's set-up (bit 0 set, bit 1 cleared), used by screens and lists (`0x180578`, `0x1DD600`, `0x397810`, `0x3A56E8`, `0x3A5758`).
- Out-of-line copies (uncalled, or reached only through vtables): `0x1DD5E0` the name keyboard screen's destroy (`0x39C0A8`) and `0x1DD600` its base's construction (vtable `0x46CDE0`); `0x1DD6F0`, `0x1DD728`, `0x1DD760` the lighter states' intermediate (`0x46CD10`) built three ways and `0x1DD798` its destroy; `0x1DD7C0` a state's pad mask = the pads no player before n uses (`fe_custom_pads`); `0x1DD848` a player's pads = one pad (`fe_custom_set_pads`); the destroys of the character select (`0x1DD888`), cheat character select (`0x1DD8B0`), character setup (`0x1DD8E8`), rider details (`0x1DD910`), uber tricks (`0x1DD938`; `0x1DD960` its empty `+0x6C`), the buy popup (`0x1DDCD8`), the confirm popup (`0x1DDF00`), the options (`0x1DDF68`), game (`0x1DDFC8`), sound (`0x1DE030`) and HUD (`0x1DE098`) options, whose `+0x5C` (end) are the empty `0x1DDFF0`, `0x1DE058`, `0x1DE0C0`; constructors of the popup (`0x1DDC18`), buy popup (`0x1DDC90`), memory card base (`0x1DDE60`), confirm popup (`0x1DDEC0`), options (`0x1DDF30`), game (`0x1DDF90`), sound (`0x1DDFF8`) and HUD (`0x1DE060`) options.
- **The popup description's accessors** (`0x1DD960`–`0x1DDC18`, one Ghidra function at `0x1DD998`): getters and setters of the button count, `+0x90`, `+0x94`, `+0x98`, the position (`+0x9C`, 12 bytes), `+0xA8`, `+0xAC`, `+0xB0` (a float), `+0xB4`–`+0xC4`, and of the five text values at `+0x04`, `+0x0C`, `+0x14`, `+0x1C`, `+0x4C` (each with a wide string 1, a plain string 2, a key 3, or a copied pair).
- `0x1DDD10`, `0x1DDD30`, `0x1DDD50`: the buy description's three setters (`0x1CA948`, `0x1CA9C8`, `buydesc_set_reward`) on an object's `+0x48` (uncalled).
- **The memory card manager's queries** (`fe_memcard_bind` stores them as callbacks): each reads a field of the current client (gp−0x10C8): `0x1DDD70` `+0x1DC`, `0x1DDD80` `+0x1F4`, `0x1DDD90` `+0x1E0` (and at `0x1DDDA0` `+0x1E4`, cleared after), `0x1DDDB0` `+0x1F0`, `0x1DDDC0` `+0x1A8` (and `0x1DDDD0` `+0x1F8`, `0x1DDDE0` `+0x1FC`, each cleared after), `0x1DDDF0` `+0x1E8`, `0x1DDE00` `+0x1EC` cleared after (and `0x1DDE10` whether a client exists). `0x1DDE20`–`0x1DDE58`: eight empty methods of the memory card base and its derivatives.

## Corrections to other docs

- [ui.md](ui.md), *The scrolling text*: `+0xB8` (the scroll bar) is set by the online agreement's and the news' transitions in (to `AgreementSlider`, `NewsSlider`), which also give the slider its arrows (`+0x7C`, `+0x80`), outline (`+0x84`) and arrow names (`+0x8C`, `+0xA5`).
- [frontend-online.md](frontend-online.md), *Online play*: the help popup has nine icons (also `ps2r1`, `ps2l1`, `ps2sel`, `actrl`), a title, up to three message keys and a bottom note, and closes when Square (`UIOptionHeld`) is let go.
- [frontend-online.md](frontend-online.md), *The rest*: `0x1DD5E0`–`0x1E0000` are not all out-of-line constructors and destructors: `0x1DD960`–`0x1DDC18` are the popup description's accessors, `0x1DDD70`–`0x1DDE10` the memory card manager's callbacks (called), and `0x1DC9D8`–`0x1DCAC8` text printing helpers.
- [frontend-online.md](frontend-online.md), *The memory card dialogs*: the confirm popup's extra methods are `+0xCC` the default item, `+0xD4` a button's label, `+0xDC` the message, `+0xE4` describe again.
- [frontend-online.md](frontend-online.md)'s rows for this range marked skim are superseded by the table below.

## Open questions

- The lobby's and the news' transitions in return 0, and `uistack_step` keeps a state in phase 4 until its transition in says done, so as read neither state reaches its start or update; how their input runs (and why the lobby's transition in has a branch for coming back from the help) is not settled. PCSX2 can't show it without EA's servers.
- The lobby's room counts are read from uninitialised stack words; what they hold depends on the earlier calls.
- `+0x6E8` in quick matchup counts down and restarts with nothing reading it.

## For the port

- **The keyboard's help popup** (corrected 2026-10-12, in the disassembly of `fe_keyboard_input` `0x1CDBE0`): Square opens it (`0x1CDDD4`: six lines, `fe_helppopup_new`) only when the online flag (gp−0x1680, `fe_set_online` `0x1A8720`) is 1 and no GameModule exists; offline Square does nothing, as `ssx3_hud::keyboard` has it. Nothing to port.
- Everything else here is online play or debug tooling, which the port leaves out.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x1BB318` | `net_create2_show_month` | read | `LBMonth` on the record's month. |
| `0x1BB388` | `net_create2_show_day` | read | `LBDay` on the day. |
| `0x1BB3F8` | `net_create2_show_year` | read | `LBYear`: the year as text, choice (year − 108) & 0xFF. |
| `0x1BB488` | `net_create2_show_gender` | read | `LBGender` on the gender. |
| `0x1BB4F8` | `net_create2_show_legal` | read | `LBLegalYesNo` on the legal flag. |
| `0x1BB568` | `net_create2_fill_gender` | read | Male 0, Female 1. |
| `0x1BB618` | `net_create2_fill_months` | read | January–December, 1–12. |
| `0x1BB7E0` | `net_create2_fill_year` | read | 103 numeric choices, the year shown. |
| `0x1BB888` | `net_create2_fill_days` | read | 1…the month's length; the day clamped. |
| `0x1BB9B0` | `net_is_leap_year` | read | Gregorian leap year. |
| `0x1BB9F8` | `net_days_in_month` | read | 28/29, 30, 31. |
| `0x1BBA60` | `net_email_valid` | read | Has `@` and `.`. |
| `0x1BBAF0` | `net_create2_legal_ok` | read | The legal check's result. |
| `0x1BBB10` | `net_create2_check_age` | read | Under 13 refused, 13–17 the parent's e-mail. |
| `0x1BBC88` | `net_create2_check_legal` | read | `kT_POPUP211AcceptLegal` unless accepted. |
| `0x1BBD50` | `net_dupname_new` | read | The duplicate-name state (id 0x4F). |
| `0x1BBDA8` | `net_dupname_setup` | read | Screen, suggestions. |
| `0x1BBE28` | `net_dupname_update` | read | The base update. |
| `0x1BBE48` | `net_dupname_object` | read | `SelectNew`, title, `SelectName0`–`3`. |
| `0x1BBF60` | `net_dupname_event` | read | New name, a suggestion, the keyboard, back. |
| `0x1BC1D8` | `net_dupname_help` | read | Its help lines. |
| `0x1BC2D8` | `net_submit_account` | read | `kT_POPUP211Submitting`, `acct`. |
| `0x1BC348` | `net_submit_persona` | read | Length check, `cper`. |
| `0x1BC448` | `net_dupname_fill` | read | Four suggestions. |
| `0x1BC538` | `net_dupname_message` | read | 0xCB, 0xD4, 0xD6, `dupl`. |
| `0x1BC6E8` | `net_dupname_child_news` | read | 0x81F, 0x80E, 0x82C. |
| `0x1BC770` | `net_dupname_verify_closed` | read | Cancel: disconnect, account memory state. |
| `0x1BC860` | `net_dupname_save_answer` | read | Save the account or log in. |
| `0x1BC9D8` | `net_dupname_acctmem_news` | read | After the memory card state. |
| `0x1BCBA0` | `net_lobby_new` | read | The lobby (0xB84 bytes, id 0x3C). |
| `0x1BCC78` | `net_lobby_setup` | read | Screen, `+0xE4`. |
| `0x1BCCF0` | `net_lobby_presence` | read | Buddy presence (1, 2). |
| `0x1BCD60` | `net_lobby_trans_in` | read | Rooms, players, arrows; returns 0. |
| `0x1BCE60` | `net_lobby_update` | read | The base update. |
| `0x1BCE80` | `net_lobby_object` | read | Lists, pairs, arrows, locks, players. |
| `0x1BD200` | `net_lobby_event` | read | Create, join, back, help, Messenger, list change. |
| `0x1BD470` | `net_lobby_password_typed` | read | Join with the typed password. |
| `0x1BD4A8` | `net_lobby_join_index` | read | Entering popup, join by index. |
| `0x1BD588` | `net_lobby_join_name` | read | Join by name. |
| `0x1BD658` | `net_lobby_create_room` | read | Name check, create. |
| `0x1BD780` | `net_lobby_message` | read | 0xDC/0xE4, 0xDF, 0xE0, 0x102. |
| `0x1BD890` | `net_lobby_error` | read | An error by the open popup. |
| `0x1BD910` | `net_lobby_join_error` | read | `pass`, `full`, `urom`. |
| `0x1BDAD0` | `net_lobby_create_error` | read | `filt`, `dupl`, `full`. |
| `0x1BDC60` | `net_lobby_answer` | read | Focus a level, scroll players; 0x101. |
| `0x1BDCE8` | — | read | A pair's question: 0x101. |
| `0x1BDD40` | `net_lobby_createroom_news` | read | OK creates the room. |
| `0x1BDDA8` | `net_lobby_password_news` | read | The password keyboard. |
| `0x1BDE30` | `net_lobby_child_news` | read | 0x823, 0x82A. |
| `0x1BDE90` | `net_lobby_help` | read | Six help lines. |
| `0x1BDFA8` | `net_lobby_show_arrow` | read | The focused level's arrow. |
| `0x1BE020` | `net_lobby_hide_arrows` | read | All four arrows hidden. |
| `0x1BE080` | `net_lobby_keep_selection` | read | Each list's remembered choice. |
| `0x1BE0F0` | `net_lobby_fill_rooms` | read | Rooms by level; counts uninitialised. |
| `0x1BE3F0` | `net_lobby_focus_level` | read | Locks, the selected room's players, peek. |
| `0x1BE558` | `net_lobby_show_players` | read | Players and arrows. |
| `0x1BE588` | `net_lobby_fill_players` | read | Ten rows from the window. |
| `0x1BE768` | `net_lobby_player_arrows` | read | Up and down arrows. |
| `0x1BE820` | `net_createroom_new` | read | The create-room popup (id 0x47). |
| `0x1BE870` | `net_createroom_setup` | read | Screen. |
| `0x1BE8D8` | `net_createroom_update` | read | The base update. |
| `0x1BE8F8` | `net_createroom_object` | read | Level list, fields, pairs. |
| `0x1BEA78` | — | read | A pair's question: 0x101. |
| `0x1BEA80` | `net_createroom_event` | read | Fields, Done, back, level. |
| `0x1BECC0` | `net_createroom_check_name` | read | `kT_POPUP231UniqueRoom` on an empty name. |
| `0x1BED70` | `net_createroom_message` | read | To the parent. |
| `0x1BEDA0` | `net_createroom_help` | read | Its help lines. |
| `0x1BEE78` | `net_logintype_new` | read | The login type (id 0x33). |
| `0x1BEEC0` | `net_logintype_destroy` | read | The buffer freed. |
| `0x1BEF18` | `net_logintype_setup` | read | Screen. |
| `0x1BEF88` | `net_logintype_update` | read | The base update. |
| `0x1BEFA8` | `net_logintype_object` | read | Use/Delete with the stored name. |
| `0x1BF270` | `net_logintype_message` | read | 0xC8, 0xC9, 0xD4. |
| `0x1BF3C0` | `net_logintype_verify_news` | read | Cancel disconnects. |
| `0x1BF480` | `net_logintype_acctmem_news` | read | The objects redone. |
| `0x1BF5F0` | `net_logintype_disconnect_news` | read | Yes: network configuration. |
| `0x1BF708` | `net_logintype_child_news` | read | 0x80E, 0x82C, 0x848. |
| `0x1BF7A0` | `net_logintype_event` | read | The four choices, back, Circle. |
| `0x1BFB28` | `net_logintype_help` | read | Its help lines. |
| `0x1BFC00` | `net_mainmenu_new` | read | The online main menu (id 0x3B). |
| `0x1C04F0` | `net_agreement_setup` | read | Screen, keys, no move sound. |
| `0x1C0588` | `net_agreement_keys` | read | 179 keys into 178 slots. |
| `0x1C0A70` | `net_agreement_destroy` | read | The keys freed. |
| `0x1C0AC8` | `net_agreement_update` | read | One key a tick into the text. |
| `0x1C0B50` | — | read | Question: 9 the thread, else 0x101. |
| `0x1C0B68` | `net_agreement_trans_in` | read | Slider and scroll bar wired. |
| `0x1C0D28` | `net_agreement_object` | read | The slider takes input. |
| `0x1C0D70` | `net_agreement_event` | read | On by `+0x18`. |
| `0x1C0ED0` | `net_agreement_message` | read | The base. |
| `0x1C0EF0` | `net_agreement_help` | read | Its help lines. |
| `0x1C0F88` | `net_quickmatch_new` | read | Quick matchup (id 0x48). |
| `0x1C1008` | `net_quickmatch_setup` | read | Screen, rules cleared. |
| `0x1C1080` | `net_quickmatch_update` | read | The 30-tick counter. |
| `0x1C10C8` | `net_quickmatch_object` | read | Lists, statics, pairs, OK, searching. |
| `0x1C1428` | `net_quickmatch_show_options` | read | `Txt_Options`, `ps2Square`. |
| `0x1C14D0` | `net_quickmatch_help` | read | Its help lines. |
| `0x1C15A8` | `net_quickmatch_event` | read | Search, abort, back, help. |
| `0x1C1820` | — | read | A pair's question: 0x101. |
| `0x1C1828` | — | read | Question: 9 the thread, else 0x101. |
| `0x1C1840` | `net_quickmatch_pass_over` | read | All fifteen items passed over or not. |
| `0x1C1A10` | `net_quickmatch_message` | read | 0xE6, 0xE7, 0xF3, 0x10C/0x112. |
| `0x1C1B90` | `net_quickmatch_child_news` | read | 0x82F. |
| `0x1C1BD0` | `net_quickmatch_timeout_closed` | read | Back to idle. |
| `0x1C1C98` | `net_ssxworld_new` | read | SSX World (id 0x4A). |
| `0x1C1CD8` | `net_ssxworld_setup` | read | Screen; disconnected check. |
| `0x1C1D58` | `net_ssxworld_update` | read | The base update. |
| `0x1C1D78` | `net_ssxworld_help` | read | Its help lines. |
| `0x1C1E50` | `net_ssxworld_object` | read | Items 0–3. |
| `0x1C1EF0` | `net_ssxworld_event` | read | News, messages, agreement, options. |
| `0x1C2140` | `net_quickmsg_new` | read | Quick messages (id 0x4B). |
| `0x1C2180` | `net_quickmsg_setup` | read | Screen, unchanged. |
| `0x1C21E8` | `net_quickmsg_update` | read | The base update. |
| `0x1C2208` | `net_quickmsg_help` | read | Its help lines. |
| `0x1C22E0` | `net_quickmsg_object` | read | `username`, `Menu`, rows. |
| `0x1C2408` | `net_quickmsg_trans_in` | read | The rows filled. |
| `0x1C2460` | `net_quickmsg_fill` | read | Ten rows. |
| `0x1C24B0` | `net_quickmsg_row` | read | `Q<n>: ` and the message. |
| `0x1C25C0` | `fe_text_fit_ellipsis` | read | Cut to the box with `...`. |
| `0x1C2788` | `net_quickmsg_event` | read | Reset, edit, back, Messenger. |
| `0x1C2A60` | `net_quickmsg_typed` | read | Stored and committed. |
| `0x1C2B90` | `net_quickmsg_child_news` | read | 0x83A, 0x83B. |
| `0x1C2BF0` | `net_quickmsg_reset_answer` | read | All reset. |
| `0x1C2C98` | `net_quickmsg_save_answer` | read | Save or leave. |
| `0x1C4580` | `net_stats_show_lists` | read | The stats' boxes shown or hidden. |
| `0x1C50A0` | `net_news_new_bare` | read | Out-of-line constructor, uncalled. |
| `0x1C50E0` | `net_news_setup` | read | Screen, the news asked for. |
| `0x1C5150` | `net_news_presence` | read | Buddy presence (1, 4). |
| `0x1C51C0` | `net_news_update` | read | The base update. |
| `0x1C51E0` | `net_news_trans_in` | read | Slider wired; returns 0. |
| `0x1C5358` | `net_news_object` | read | `NewsMenu` active. |
| `0x1C53B0` | `net_news_event` | read | Back, Messenger, help. |
| `0x1C5468` | — | read | Question: 4 nothing, else 0x101. |
| `0x1C5478` | `net_news_message` | read | 0xE2: the text set. |
| `0x1C5588` | `net_news_help` | read | Its help lines. |
| `0x1D11E0`, `0x1D12D8` | — | read | Posters: icon file, reset (43). |
| `0x1D1378`, `0x1D1388`, `0x1D13D8`, `0x1D1470` | —, `fe_gallery_cards_icon`, `fe_gallery_cards_list`, — | read | Cards (116). |
| `0x1D1510`, `0x1D1520`, `0x1D1570`, `0x1D1608` | —, `fe_gallery_art_icon`, `fe_gallery_art_list`, — | read | Art (100). |
| `0x1D16A8`, `0x1D16B8`, `0x1D1708`, `0x1D17A0` | —, `fe_gallery_videos_icon`, `fe_gallery_videos_list`, — | read | Videos (2). |
| `0x1D1840`, `0x1D1850`, `0x1D18A0`, `0x1D1938` | —, `fe_gallery_toys_icon`, `fe_gallery_toys_list`, — | read | Toys (28). |
| `0x1D3CC8` | `fe_peakroom_event` | read | Focus, chosen, back. |
| `0x1D50C0` | `net_reconnect_setup` | read | Screen. |
| `0x1D5128` | `net_reconnect_object` | read | `kT_POPUPCMNReconnecting`. |
| `0x1D5180` | `net_reconnect_message` | read | 0xC9, 0xD4, 0x101, 0x111. |
| `0x1D5288` | `net_reconnect_child_news` | read | 0x102 or the login type's. |
| `0x1D52C8` | `net_reconnect_netcfg_news` | read | Network configuration. |
| `0x1D8578` | `fe_memcard_show_dialog` | read | The confirm popup built or described. |
| `0x1D9A10` | `fe_confirmpopup_new` | read | The confirm popup; modes by gp−0x10B4. |
| `0x1D9AC8` | `fe_confirmpopup_describe` | read | Yes/No, message, mode. |
| `0x1D9C18` | `fe_confirmpopup_set_button` | read | A button's wide label. |
| `0x1D9CF0` | `fe_confirmpopup_set_message` | read | The message. |
| `0x1D9D60` | `fe_confirmpopup_set_default` | read | The default item. |
| `0x1D9D90` | `fe_helppopup_new` | read | The help popup (id 0x4C). |
| `0x1D9E00` | `fe_helppopup_setup` | read | `help_popup` with thread 0. |
| `0x1D9E68` | `fe_helppopup_message` | read | Network events to the parent. |
| `0x1D9EB0` | `fe_helppopup_update` | read | Closed when Square is let go. |
| `0x1D9F78` | — | read | Takes all input. |
| `0x1D9F80` | `fe_helppopup_object` | read | Texts, icons, lines. |
| `0x1DA158` | `fe_helppopup_message_text` | read | Message keys joined and wrapped. |
| `0x1DA280` | `fe_helppopup_trans_in` | read | Lines and icons laid out. |
| `0x1DA4C0` | `fe_helppopup_event` | read | Back closes. |
| `0x1DA4F0` | `fe_helppopup_clear` | read | The description cleared. |
| `0x1DA558`, `0x1DA570`, `0x1DA578` | `fe_helppopup_set_line`, `fe_helppopup_set_count`, `fe_helppopup_set_message` | read | Its fillers. |
| `0x1DA588` | `dbgnet_nop` | read | Returns its argument; uncalled. |
| `0x1DA690`, `0x1DA830`, `0x1DA9D0` | `dbgnet_create_account_new`, `dbgnet_login_new`, `dbgnet_login_method_new` | read | The account menus. |
| `0x1DAB10`, `0x1DAC18`, `0x1DAD00` | `dbgnet_create_persona_new`, `dbgnet_delete_persona_new`, `dbgnet_select_persona_new` | read | The persona menus. |
| `0x1DAE68`, `0x1DAF50`, `0x1DB070`, `0x1DB190`, `0x1DB2F8` | `dbgnet_select_room_new`, `dbgnet_occupants_new`, `dbgnet_chat_new`, `dbgnet_challenge_new`, `dbgnet_abort_new` | read | Rooms, occupants, chat, challenge, abort. |
| `0x1DB378`, `0x1DB460`, `0x1DB570`, `0x1DB668` | `dbgnet_delete_persona_fill`, `dbgnet_select_persona_fill`, `dbgnet_select_room_fill`, `dbgnet_occupants_fill` | read | Their items filled. |
| `0x1DB760` | `std_list_clear` | read | A circular list emptied. |
| `0x1DBB00`–`0x1DBCB0` (10) | `dbgnet_abort_chosen`, `dbgnet_challenge_chosen`, `dbgnet_chat_chosen`, `dbgnet_occupants_chosen`, `dbgnet_select_room_chosen`, `dbgnet_select_persona_chosen`, `dbgnet_create_persona_chosen`, `dbgnet_delete_persona_chosen`, `dbgnet_create_account_chosen`, `dbgnet_login_chosen` | read | The menus' `+0x1C` (table above). |
| `0x1DBCE0` | `fe2_static_init` | partly read | Colour records and the code table; the individual colours not listed. |
| `0x1DC948`, `0x1DC978`, `0x1DC980`, `0x1DC988` | `femode_base_destroy`, —, —, `femode_debug_base_destroy` | read | FEModule bases. |
| `0x1DC9D8`, `0x1DCA18`, `0x1DCA88`, `0x1DCAC8` | `text_printf`, `text_printf_scaled`, `text_printf_centred`, `text_printf_alt` | read | Formatted text helpers. |
| `0x1DCB08` | `femodule_camview_destroy` | read | The camera view part. |
| `0x1DCB38` | `three_strings_destroy` | read | Three strings and a vtable. |
| `0x1DCBB8`, `0x1DCBD8` | `femodule_rider_view_nth`, `femodule_rider_view_get` | read | Rider views on `+0xB0`. |
| `0x1DCC20`, `0x1DCC50`, `0x1DCC80`, `0x1DCC88`, `0x1DCCA0` | `strings_base_destroy`, `strings_base_set_mode`, —, `strings_base_init`, — | read | The locale's base. |
| `0x1DCCC0`, `0x1DCCF0` | `fe_custom_destroy`, — | read | The engine's custom object. |
| `0x1DCD40` | — | read | `FEUIInput`'s `+0x13C`. |
| `0x1DCD48` | `fedebug_module_destroy` | read | The debug front end module. |
| `0x1DCDA0` | `dbgnet_continue_destroy` | read | The one-item `Continue` menu (`0x17D270`). |
| `0x1DCDE8`, `0x1DCE68`, `0x1DCEE8`, `0x1DD010`, `0x1DD0A8`, `0x1DD110`, `0x1DD2A0`, `0x1DD338`, `0x1DD3E0`, `0x1DD488`, `0x1DD508` | `dbgnet_login_destroy`, `dbgnet_create_account_destroy`, `dbgnet_login_method_destroy`, `dbgnet_delete_persona_destroy`, `dbgnet_create_persona_destroy`, `dbgnet_select_persona_destroy`, `dbgnet_select_room_destroy`, `dbgnet_occupants_destroy`, `dbgnet_chat_destroy`, `dbgnet_challenge_destroy`, `dbgnet_abort_destroy` | read | The menus' destructors. |
| `0x1DD578` | `feuiinput_destroy` | read | `FEUIInput`'s destructor. |
| `0x1DD5A8`, `0x1DD5B0`, `0x1DD5B8` | —, —, — | read | `+0x14C`, `+0x154`, `+0x15C`. |
| `0x1DD5C8` | `ui_flags16_init` | read | Bit 0 set, bit 1 cleared. |
| `0x1DD5E0`, `0x1DD600` | `fe_kbdscreen_destroy`, `fe_kbdscreen_base_new` | read | The name keyboard screen's out-of-line pieces. |
| `0x1DD6F0`, `0x1DD728`, `0x1DD760`, `0x1DD798` | `fe_lightstate_new_a`, `fe_lightstate_new_b`, `fe_lightstate_new_c`, `fe_lightstate_destroy` | read | The lighter states' intermediate. |
| `0x1DD7C0`, `0x1DD848` | `fe_state_mask_after_players`, `fe_state_set_player_pad` | read | Pad masks. |
| `0x1DD888`, `0x1DD8B0`, `0x1DD8E8`, `0x1DD910`, `0x1DD938`, `0x1DD960` | `fe_charselect_destroy`, `fe_cheatchar_destroy`, `fe_charsetup_destroy`, `fe_riderdetail_destroy`, `fe_ubertrick_destroy`, — | read | Destructors; the uber tricks' empty `+0x6C`. |
| `0x1DD998` | `popupdesc_set_position` | read | And the accessors after it. |
| `0x1DDC18`, `0x1DDC90`, `0x1DDCD8` | `fe_popup_new_bare`, `fe_buypopup_new_bare`, `fe_buypopup_destroy` | read | Out-of-line copies. |
| `0x1DDD10`, `0x1DDD30`, `0x1DDD50` | `buydesc_thunk_a`, `buydesc_thunk_b`, `buydesc_thunk_c` | read | The buy description's setters on `+0x48`. |
| `0x1DDD70`, `0x1DDD80`, `0x1DDD90`, `0x1DDDB0`, `0x1DDDC0`, `0x1DDDF0`, `0x1DDE00` | —, —, —, —, —, —, — | read | The manager's queries (with the unnamed ones between). |
| `0x1DDE20`–`0x1DDE58` (8) | — | read | Empty methods. |
| `0x1DDE60`, `0x1DDEC0`, `0x1DDF00` | `fe_memcard_base_new_bare`, `fe_confirmpopup_new_bare`, `fe_confirmpopup_destroy` | read | Out-of-line copies. |
| `0x1DDF30`, `0x1DDF68` | `fe_options_new_bare`, `fe_options_destroy` | read | The options. |
| `0x1DDF90`, `0x1DDFC8`, `0x1DDFF0` | `fe_optgame_new_bare`, `fe_optgame_destroy`, — | read | Game options. |
| `0x1DDFF8`, `0x1DE030`, `0x1DE058` | `fe_optsound_new_bare`, `fe_optsound_destroy`, — | read | Sound options. |
| `0x1DE060`, `0x1DE098`, `0x1DE0C0` | `fe_opthud_new_bare`, `fe_opthud_destroy`, — | read | HUD options. |
