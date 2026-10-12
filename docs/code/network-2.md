# Online play, second pass: the lobby, the buddy server, the set-up exchange and the library glue

The functions in `0x255298`–`0x268030` that [network.md](network.md) left skimmed (round of 2026-10-12): 309 functions, each decompiled or disassembled, its constants and strings resolved (`code-strings`, the ELF's words), callers found with `code-calls`/`code-refs`. network.md stays the reference for what touches the race (the game comm, the handshake, the lockstep input, the desync check, the limits); this doc reads the rest class by class: the channel's remaining methods, DNAS, the lobby (`LobbyMan`), EA Messenger (`BuddyMan`), the connection watcher and the peer, the set-up exchange's helpers (`cSetupMan`), the shared login (`cSharedLoginMan`), the USB keyboard, voice chat, and the event classes. Online play can't run today (EA's servers are gone), so none of this is ported; what it changes in a race is under *For the port* at the end.

EA's network library (DirtySock and its lobby, buddy and tag-field code, `0x3E0000`–`0x3F5000`) and Sony's (DNAS `0x3FC000`…, the USB keyboard `0x40C000`…) are called, not read (PLAN.md §2); calls into them are described by what the glue does with them, since the executable carries no library names.

**Tag-field records.** Every lobby and buddy command and reply is a text record of named fields (`NAME=…`). The glue builds one in a stack buffer with the library's set-string (`0x3EBD68`), set-number (`0x3EBA28`), set-flags (`0x3EBB10`), set-raw (`0x3EC3C8`) and set-number-list (`0x3EBFA8`), and reads replies with find (`0x3EB2C0`), get-string (`0x3ECF60`), get-number (`0x3ECB18`) and get-number-list (`0x3ED260`, a comma-separated list). A value that begins with `'` is sent with a back-quote in front (`lobby_tag_set_escaped`) and a leading back-quote is dropped on reading (`lobby_tag_get_unescaped`).

## The channel and the library glue

The comm system's channel ([network.md](network.md), *The connection*) is a two-level class. **The base** (vtable `0x480C90`, made by `chan_base_construct`): `+0x00` open, `+0x04` error, `+0x08` the vtable. Its methods do nothing: `+0x14` close clears the two flags (`chan_base_close`, through `0x267AD0`), update nothing, connected 0, latency 1/60 s (gp−0x4A64, `0x3C888889`), receive and send 0. **`cDSockChannel`** (vtable `0x480C40`): `+0x0C` the deleting destructor (`dsockchan_delete`), `+0x14` close (`dsockchan_close`), `+0x1C` update (`dsockchan_update`), `+0x24` connected (`+0x0C` = 2), `+0x2C` the latency (`0x256680`, `+0x10`), `+0x34` 1, `+0x3C` receive (`dsockchan_receive`), `+0x44` send (`dsockchan_send`). Its fields: `+0x0C` the link state (0 closed, 1 listening or connecting, 2 connected, 3 timed out, 4 failed), `+0x10` the latency (s), `+0x14` a failure flag, `+0x18` the socket, `+0x1C` the link.

- **Opening** (`dsockchan_open(address, port)`, from `comm_open_channel`): the error cleared, the old link closed through the vtable, the base opened, a socket made (`0x3E69F0`) and given `"address:port:port"` (`0x3E6B28`, control 0x102); state 1.
- **State 1** (`dsockchan_poll_accept`): when the socket has a peer (`0x3E6BB0`), a link is made on it (`0x3E62D8`, buffer 0x237C) and the state is 2.
- **State 2** (`dsockchan_poll_link`): the link's status (`0x3E6540`): **more than 30,000 ms since the last packet** sets the error and state 3; a link no longer up (status byte `+0x45` = 0) closes the channel with the error; otherwise **the latency is smoothed: `(latency × 4 + min(ping_ms × 0.001, 1)) × 0.2`** (gp−0x4B88 = 0.001, gp−0x4B84 = 0.2; the ping is the status's `+0x0C`). A failure flag set by the library gives state 4. That latency is what the input sync's lead and the handshake's latency read ([network.md](network.md), *Lockstep input*).
- **Sending** (`dsockchan_send(data, n)`): only connected and without error: a 4-byte header (byte 2 = 5, byte 3 = n) and the payload, sent unreliably (`0x3E6868`, mode 1); true when the library took it.

**Configurations** (`comm_read_configs`, from the network configuration screen and the debug menu): the library reads the memory card's network configurations, at most 10, into `0x536190`; the count into gp−0x24C.

**Memory hooks.** DirtySock allocates through `dirty_mem_alloc`/`dirty_mem_free` (tag `RpcAlloc`, `mem_alloc_array`); another library family (voice, USB, the shared login) through `tib_mem_alloc`/`tib_mem_free` (tag `TibExtMemAlloc`; size + 0x400, flag 0x23000000 when 32-byte aligned).

**The game comm's packets** come from `gamecomm_packet_alloc` (0xF0 bytes, `tGameCommPacket`) and go back through `gamecomm_packet_free`.

## DNAS (`DNASMAN`)

Sony's network authentication, driven by the DNAS screen (`fe_dnas_*`, [fe-screens-2.md](fe-screens-2.md)) or, blocking, by `dnas_authenticate` (debug, `0x17B550`). The DNAS library is Sony's; this is its wrapper (0xA50 bytes):

| Field | |
|---|---|
| `+0x00` | state: 1 loading the overlay, 2 loading the authentication data, 3 loaded, 4 authenticating, 5 done |
| `+0x04`, `+0x08` | the overlay (`ElfData`, 0x195000 bytes) and its size |
| `+0x0C`, `+0x10` | the authentication data (`AuthData`, 0x10000 bytes) and its size |
| `+0x14` | the authentication handle |
| `+0x18` | the file read in progress (−1 none) |
| `+0x1C` | failed |
| `+0x20` | the language |
| `+0x24` | the library's parameter block (0xA0 bytes) |
| `+0xC4` | its result (0x38C bytes); `+0x450`, `+0x650`, `+0x850` the three error texts converted |

- `dnasman_load(language)`: reads `OVERLAY.DAT` (from `slesovf.big`, opened at boot by `net_open_overlay_big` with priority 100, handle gp−0x234) into the overlay buffer; when read, the library takes the overlay (`0x3FCBC0`), and `CONFIG.DAT` is read into the authentication buffer, then **unscrambled by XOR with the four bytes `AB 48 89 23`** (gp−0x220), repeating.
- `dnasman_start_auth`: the parameter block filled: the authentication data and its size, an 8-byte value (gp−0x230: `0B B1 77 EE 57 54 7A CF`), 8, the library's version string (`0x3F3B60`), the title `SLES_51697`, the language; state 4 and the library started (`0x3FCCC0`).
- `dnasman_tick`: per state; at 4, once the library reports done, its result is read and the error texts converted; state 5, `+0x1C` = whether it failed.

## The lobby (`LobbyMan`, gp−0xB0)

EA's lobby server (`ps2ssx04.ea.com`, port **11050**). The lobby library object (`+0x54`) is made by `lobby_api_create` with the product `SSX-ER-PS2-2004`, the version `PS2/Beta 1.04EU-Sep 17 2003`, the language and `SLES_51697`; it calls back the lobby for four kinds of server message (the pointer-to-member trampolines `0x2687B8`… in [paths-input-2.md](paths-input-2.md)): 0 (`lobby_on_kind0`), 1 messages (`lobby_on_message`), 3 status (`lobby_on_status`), 4 the game's start (`lobby_on_game_start`, [network.md](network.md)).

**Requests.** `lobby_request` (`0x25B330`, read in network.md) sends a command with a 20 s timeout and **sets the lobby's state to the request's step until the reply comes**; each reply handler sets the state back to 1 and posts an event. **Events** are `NetEvent`s (8 bytes or more: `+0x00` the code, `+0x04` the vtable, then the payload) put at the tail of the list `+0xEC`/`+0xF0`; the lobby's tick hands them out in order (below). The buddy server and the set-up manager post onto the same list.

**Fields** (additions to [fe-screens-2.md](fe-screens-2.md)'s):

| Field | |
|---|---|
| `+0x00` | the state (below) |
| `+0x04` | the server's address (also gp−0xC0) |
| `+0x08`, `+0x0C` | logged in; online (the news received) |
| `+0x10` | a disconnection to handle |
| `+0x14` | connecting with a known address |
| `+0x18`, `+0x1C` | the login's `CPAT` received; its 33 decoded bytes (sent back as `CDEV`) |
| `+0x40` | the last request's id |
| `+0x44` | a user query outstanding |
| `+0x50` | the persona being deleted |
| `+0x54`, `+0x58` | the library object; the name lookup while resolving |
| `+0x5C`, `+0x60`, `+0x64` | the room list, the user list, a third list |
| `+0x84` | the room joined |
| `+0x90`, `+0x94` | the host's and the client's persona in a game |
| `+0x9C`, `+0xA0` | the game's `AUTH` and `WHEN` |
| `+0xA4` | the options sent with a challenge or quick match |
| `+0xB4` | this console challenged |
| `+0xB8`–`+0xC8` | my rank, wins, games, a third stat, −1 |
| `+0xE0`, `+0xE4` | two timers (s), counted down by the frame time |
| `+0xE8` | the server's name |
| `+0xF4` | a persona-keyed store (`lobby_open_persona_store`) |
| `+0xF8`, `+0x100` | the leaderboard shown; the number of boards (`slot`) |
| `+0x104`, `+0x178`, `+0x1EC` | per board (29): the entries known, the request outstanding, the list |
| `+0x260` | the account form (`lobby_reset_account_form`: month 1, day 1, **year 1985**, the rest 0) |
| `+0x274`, `+0x284` | up to four name suggestions (`OPTS`) and their count |
| `+0x2B0`–`+0x2EC` | the logged-in account: name, password twice, e-mail, the two `SPAM` choices |

**States:** 0 no library, 1 idle, 2 resolving the server's name, 3 connecting, 4 creating an account, 5 editing it, 6 asking for a lost account, 7 a lost password, 8 logging in, 9 choosing a persona, 0xA creating one, 0xB deleting one, 0xC joining a room, 0xE asking for the news, 0x10 reporting abuse, 0x11 creating a room, 0x12 asking for a quick match, 0x14 waiting for one, 0x15 a challenge's host confirming, 0x16 a challenge sent, 0x17 a challenge accepted, 0x18 locked (waiting for the game), 0x19 in a game, 0x1A waiting for the buddy server, 0x1B going online.

**The tick** (`lobby_tick`, from `femodule_tick` and the debug lobby): nothing until the library exists. The library's idle and status; the persona store opened once logged in. A pending disconnection disconnects and posts 0x115. Then by state: **2** the name lookup polled: an address moves to 3 (30 s, connect on 11050), a failure posts error `dnsf`; **3** a server status 0x400 posts error `down` with the server's text, the timer running out posts `time`; **0x1A** the buddy server's error posts 0x103, its login moves to 1 with 0xDA; **0x17** and **0x18** time out (0x112; 0x17 drops the challenger, 0x18 aborts the challenge); **0x14** times out with 0xE6 and cancels the quick match; any other non-idle state, or a user query outstanding, times out with `time`. Unless in a game, a live peer connection is closed (`net_peer_close(…, 0)`), or the comm system's channel 0 closed. The two room lists refreshed while online. Both timers lose the frame time (gp−0x848 `+0x14`). Always: the buddy server's tick, then each queued event to `lobby_dispatch_event` (`0x17D2D0`: the debug lobby's hook when gp+0x1E20 is set, then `0x258F58`, the front end) and deleted. gp+0x20E4 keeps the last whole second of a challenge's timer; nothing reads it.

**Commands** (the four-letter command, its fields, the state while waiting, the events):

| Function | Command | Fields | Step | Events (asked → answered) |
|---|---|---|---|---|
| `lobby_connect(addr_known)` | (connect) | | 2 or 3 | 0xC8 → 0xC9 (`lobby_on_connected` sends `sele` `ROOMS=1 USERS=1 RANKS=0 MESGS=1 GAMES=1`) |
| `lobby_create_account(form)` | `acct` | `NAME`, `PASS`, `SPAM` (two Y/N), `MAIL`, `PMAIL` (when given), `GEND` F/M, `BORN` yyyymmdd, `DEFPER` 0, `ALTS` 4, `MINAGE` 13, `LANG` | 4 | 0xCA → 0xCB; `tooy` gives 0x102 with `AGE`; `dupl` keeps the suggestions |
| `lobby_edit_account(form)` | `edit` | `NAME`; `PASS`+`CHNG`, `SPAM`, `MAIL` by the form's changed flags | 5 | 0xCD → 0xCE |
| `lobby_lost_account(mail)` | `lost` | `MAIL` | 6 | 0xD1 → 0xCF |
| `lobby_lost_password(name)` | `lost` | `NAME` | 7 | 0xD0 → 0xD2 |
| `lobby_login` | `auth` | `NAME`, `PASS`, `TOS` 1, `MID`, `PID`, `HWFLAG`, `HWMASK` | 8 | 0xD3 → 0xD4; `lock` gives 0x102 with `DATE`, `INTRO` |
| `lobby_select_persona(name)` | `pers` | `PERS`, `MID`, `PID`, `CDEV` | 9 | 0xD9 → 0xDA, then `onln` |
| `lobby_go_online` | `onln` | `PERS` | 0x1B | → `STAT` (wins, games, a third), `R` rank, then the news |
| `lobby_create_persona(name)` | `cper` | `PERS` | 0xA | 0xD5 → 0xD6 |
| `lobby_delete_persona(i)` | `dper` | `PERS` | 0xB | 0xD7 → 0xD8 |
| `lobby_join_room(name, pass)` | `move` | `NAME`, `PASS` | 0xC | → 0xDC |
| `lobby_create_room(level, name, pass)` | `room` | `NAME` `level.name`, `PASS` | 0x11 | → 0xE4 |
| `lobby_peek_room(i)` | `peek` | `NAME` | — | |
| `lobby_send_chat(text)` | `mesg` | `TEXT` | — | |
| `lobby_send_private(name, text)` | `mesg` | `PRIV`, `TEXT`, `ATTR` 0x40004000 | — | |
| `lobby_ping_user(name)` | (ping) | 5,000 ms | — | → 0xE5 (`PING` ms, 32,656 on failure) |
| `lobby_report_abuse(name)` | `rept` | `PERS`, `LANG` | 0x10 | → 0xE8 |
| `lobby_request_news(n)` | `news` | `NAME` n | 0xE | `new1` → 0xE2 (the text); `new0` → online, the buddy server, 0x111 |
| `lobby_find_user(name)` | `user` | `PERS` | — | → 0xE3; my own name gives 0x10E at once |
| `lobby_show_board(i)`, `lobby_request_snap` | `snap` | `INDEX`, `CHAN` 4, `START`, `RANGE`, `SEQN` | — | → 0xE1 |
| `lobby_quick_match(opts, mask)` | `quik` | `KIND` `DeathRace`, `QMFP` (the options) | 0x12 → 0x14 | |
| `lobby_cancel_quick_match` | `quik` | `KIND` `*` | 1 | 0xE7 |
| `lobby_send_report` | `rank` | below | — | 0x100 → 0x101 |

**The login's hardware flags**: `HWFLAG` has bit 2 from the connection type (unless type 1), 0x10000 and 0x20 from its bits 4 and 3, **0x800 when a USB keyboard is connected**, 0x100 when the headset is; `HWMASK` is 0x900, with 0x10024 unless the connection type is 1.

**Going online** (`new0`, `lobby_on_news`): the buddy server's name, port (default 13505), resource (default the product) and message timeout (default 864,000) from the news record; the buddy server connected with my persona and password; event 0x111.

**Challenges** (private messages `challenge`, `lockChal`, `abortChal`, `decline`, `ignore`, `badversion`):
- **Sending** (`lobby_challenge(name, options)`): `challenge` followed by the event (`newrace_event`), kind `0x535610`, type `0x535612`, the session flag `0x534534` (ranked), bits 6 and 8 of `0x5302D0`, the word `0x535604`, bit 7 of `0x5302D0`, **the build tag `EU_R_F004`**, my wins, games, third stat and rank; state 0x16.
- **Receiving** (`lobby_on_message`, `priv` with attribute bit 30 and not bit 21): a challenge from a blocked name is answered `ignore`, one with another build tag `badversion`; one from the player I'm challenging myself aborts mine (`lobby_abort_challenge(1, 1)`); otherwise it goes to the buddy server's challengers (`buddy_add_challenger`, event 0xEC).
- **Accepting** (`lobby_accept_challenge(name, options)`): `lockChal` to the challenger, state 0x17, event 0x110 (`lobby_send_lockchal`, 20 s). The challenger in 0x16 receiving it confirms as host (`lobby_chal_host`: command `chal` with `PERS` and `HOST` 1, step 0x15); the reply's `MODE` `chal` sends `lockChal` back and moves to 0x18, `play` moves to 0x18 with 20 s. The accepter in 0x17 receiving `lockChal` sends `chal` with `HOST` 0 (`lobby_chal_guest`, step 0x18). The server's start message then begins the game (`lobby_on_game_start`).
- `decline` (0xED), `ignore` (0xF0), `badversion` (0xF2) put a challenger in 0x16 back to idle; `abortChal` drops the challenger and, from the player concerned, ends 0x15–0x18 (0xEE).
- `chat` lines (unless blocked) and `cast` broadcasts (`*broadcast* ` in front) become `ChatEvent`s 0xDE.

**The race report** (`lobby_send_report(by_host_flag, host_index, client_index, mine, theirs)`, from the reconnect screen on 0x111 with `0x534860` and `0x53490C`). The command is **`rank`**, not `REPT` ([network.md](network.md) calls the report `REPT`; that is one field). **Player 0 is always the host on both consoles**: the client swaps its own and the other's data. Fields: `WHEN` (raw), `REPT` (this console's persona: `+0x90` on the host, `+0x94` on the client), `AUTH` (when asked), then from the game comm (gp−0x21C): `COMMERR` `+0x30`, `SCOMERR` `+0x18`, `PINGRSLT` `+0x9C`, `STALLCNT` `+0xB4`, `CERRSTAT` `+0x1C`, `CERRFLGS` `+0x20`, `DIDQUIT0/1` `+0x10`/`+0x14` (by side), `FINISH0/1` `+0xA0`/`+0xA4`, `DNF0/1` the race's flags `0x5360A8[index]`, `RSLTSLCK` (gp−0x848 `+0xC0`'s `+0x9C`), `RACETRA0` the event, `RACEEVE0` the type byte (on events 14–16, 1 unless the type is 4, then 0), `DESYNC` `+0x0C`. Per side: `NAME`, `QUIT` (seconds from the race's start to the quit, unless that side finished), `CHEAT` (the end reason `+0x24`/`+0x28`), `DISC`, `CHARACTER` (`0x534858`, `0x53485C`), `RACETIM` or `SCORE` (by the type, from `0x536040[index]`), and from the stats record (words): `SPINDEG` 0, `FLIPDEG` 1, `NUMGRAB` 2, `NUMRAIL` 4, `NUMTLAN` 5, `NUMUTRI` 6, `NUMRESE` 9, `NUMWIPE` 10, `NUMFRAG` 11, `NUMDEAD` 12, `NUMPLAY` 13, `NUMCCHL` 14, `NUMPLAB` 15, `NUMSLAB` 16, `AIRTIME`, `GRABTIM`, `RAILDIS`, `BAIRTIM`, `BGRABTI`, `BRAILDI` 17–22, `MAXSPEE`, `MAXAVSP`, `SUMSPEE`, `SUMTICK` 24–27 (floats truncated), `TRICKL1`–`6` 28–33, `BESTRPO` 36, `POINTS` 39, `PLOSTWI` 41, `PLOSTRE` 42. The reply: success, or a `rank` error in an unranked game, posts 0x101; another error 0x102 then 0x101.

## EA Messenger (`BuddyMan`, gp+0x250)

Fields: `+0x00` the server's name, `+0x40` the port (−1 none), `+0x44` the persona, `+0x64` the password, `+0xA4` the message timeout, `+0xA8`–`+0xB4` the private messages (a vector of `cPrivateMessage`: sender, text, date; vtable `0x46D500`), `+0xB8`–`+0xC4` the challengers (a vector of `cChallenger`, 0x40 bytes, vtable `0x480A50` at `+0x3C`), `+0xC8` the library object, `+0xCC` the roster, `+0xD0` the error, `+0xD4` a 30 s timeout, `+0xD8` connecting, `+0xDC` a disconnection asked, `+0xE0` logged in, `+0xE8` the roster complete, `+0xEC` the resource.

- **Connecting** (`buddy_connect(server, port, persona, password, resource)`): the library object made once (`buddy_make_api`, product `ssx3`, the language, the date string `2003-10-20`), the login `persona:password` with resource `/cso/` + resource; its status (`buddy_on_status`): `auth` success makes the roster (sorted by name, `buddy_roster_compare`), sets the presence (1) and `+0xE0`; failure posts 0x104 and asks for a disconnection; a lost connection asks for one too. `buddy_online` is "made, not connecting, logged in"; `buddy_reconnect` retries with the stored login. `buddy_tick` runs the library and does an asked disconnection. `buddy_disconnect` sets the presence to 0, declines and deletes every challenger, and frees the library object.
- **The roster** (each entry: the name at `+0x00`, the presence at `+0xA7` bit 0, the flags at `+0xA8`: bit 2 buddy, bit 9 blocked, bit 20 temporary, bit 23 with it). **Limits: 40 buddies and blocked names together, 10 temporary entries** (`buddy_add`: result 1 or the kind when full, 3 for my own name); `buddy_set_kind(name, kind)` (0 buddy, 1 blocked, 2 temporary) removes the entry and adds it back unless it already had that kind, so it toggles (the front end's add/remove and block/unblock); blocking or removing someone also drops their challenge. A message or challenge from someone not on the roster adds them as temporary, dropping the first temporary entry when 10 are held (`buddy_drop_temporary`: their messages removed, a challenge from them declined) and posting 0x108.
- **Messages** (`buddy_on_message`, from the library): `TYPE`, `USER`; unless blocked, `SUBJ` + `BODY` as the text and `TIME` as `%02d/%02d/%02d, %02d:%02d GMT`, stored (`buddy_store_message`); **a rostered sender with more than 30 waiting loses their oldest**; event 0x109. `buddy_send_message(to, text)` sends `TYPE` C with the message timeout.
- **Presence** (`buddy_set_presence(state, location, s1, s2, s3)`): `S` the resource, `SSXID` 3, `LOCID` the location, `SZ1`–`SZ3`, the text "is playing SSX 3"; the state 0–3 (−1 otherwise).
- **Challengers** (`buddy_add_challenger`): an older challenge from the same name removed; a blocked name ignored; the record: name, build tag, `+0x08` the event, `+0x0C` kind, `+0x10` type, `+0x14` ranked, `+0x18`, `+0x1C`, `+0x24` the three option bits, `+0x20` the word `0x535604`, `+0x28` rank, `+0x2C`–`+0x34` wins, games, third stat; event 0xEC. `buddy_remove_challenger` answers `decline`, deletes the record and removes a temporary entry with no messages waiting.

## The connection watcher and the peer

The front end module's two online objects ([frontend.md](frontend.md)): **the connection watcher** (`+0xB5AB0`, vtable `0x480A38`, `net_watch_construct`/`net_watch_delete`) and **the peer** (`+0xB5ABC`, vtable `0x480A20` at `+0x14`, `net_peer_construct`/`net_peer_delete`). `net_watch_disconnect(reason)` disconnects the buddy server and the lobby and, unless the comm system is still idle, the connection, posting a `NetErrorEvent` 0x116 with the reason when one is given. `net_peer_close(why)` closes the peer's channel and stops voice chat, deletes the set-up manager, leaves the lobby's game, and posts 0x10C (why 1) or 0x112 (why 0).

## The set-up exchange (`cSetupMan`, gp+0x2F4)

300 bytes: `+0x00` the state, `+0x04` a packet being received, `+0x08`/`+0x0C` and `+0x10` a 32-deep ring of received packets, `+0x90`/`+0x94` and `+0x98` a ring of packets waiting to be sent, `+0x120` the comm channel, `+0x124` hosts, `+0x128` **the session flag `0x534534` (ranked)**. Made by `setupman_create` from `net_peer_tick` with the peer's channel, its host flag and `0x534534`; its packets are the game comm's (0xF0 bytes, a 4-byte header with channel 0 and the length): `setupman_pump_in` fills the ring from the channel, `setupman_receive` takes one, `setupman_send` sends at once or queues (the queue has no bound check), `setupman_flush` sends the queue.

**Messages** are 20 bytes: a kind, a value, a word and seven bytes. **The rider's attributes** (`setupman_send_pick(kind, rider, state)`): seven stat bytes of the rider from the stats manager (stats 1, 3, 0, 4, 6, 5, 2 of profile 0, `stats_get_by_char_*`), **or 40 for all seven in a ranked game**. The receiver keeps the other rider's character in slot 1 and in `0x53485C` and its seven bytes at `0x5349D8` (`setupman_take_remote`); the local pick goes to slot 0 and `0x534858` (`setupman_take_local`). The kinds sent: 1–5 the picks (host and client each have their own), 6–9 two kinds of option changes (events 0xFB, 0xFC), 0xA–0xD ready and not ready, 0x10 my lobby rank at the start (`setupman_send_rank`), 0xF8/0xFA leaving (`setupman_leave`, state 0xB, the lobby's game left with the code; 0xF9 posts 0x10C and sends 0xF8). The state steps: 1–2 → 4 on the host's own pick, 3 → 5; 1 → 2 on the client's; 4 → 2 on the host unpicking; ready moves 5–7 → 9 and 8 → 10 on the host, not ready 9 → 7.

## The shared login (`cSharedLoginMan`, gp+0x2F8)

The EA account file shared between EA games on the memory card, run by EA's shared-login library through a table of card callbacks (`0x442618`): list, use port, open, close, mkdir, remove a file, remove a folder, read, write, seek, flush, a poll and a name. Each callback starts the PS2 card device's operation (`memcard_*`, [saves-2.md](saves-2.md)) and records which (gp+0x2FC); the poll (`sharedlogin_cb_poll`) reports done, busy or the error mapped from the card's (`sharedlogin_map_error`). The object (8 bytes): `+0x00` the job state, `+0x04` its error. Jobs (`sharedlogin_check`, `_overwrite`, `_save`, `_delete`, `_format`: states 2, 6, 10, 14, 18) start when the card is idle, then the library's result moves each to its done or failed state (4/5, 8/9, 12/13, 16/17; the format 21/22). The login record (`0x536160`, 0x24 bytes): the name (17 bytes) and the password (17) given by `sharedlogin_set_name`/`_set_password`.

## USB keyboards and voice chat

- **`cUsbKeyboard`** (gp+0x318, 0x464 bytes, made by `iop_load_modules`): Sony's USB keyboard library opened with a connect callback (`usbkb_on_connect`: two library settings, `0x40C3B0` and `0x40D020`, each 0, for the new keyboard). Per keyboard (eight, 0x8C bytes each): a write and a read count and a ring of 64 two-byte keys; `+0x88` bit 0 connected. `usbkb_read_key(n, &a, &b)` takes the next key (−1 for a zero byte); the front end's input and the menu system read it.
- **`cVoipMan`** (gp+0x31C, 8 bytes: `+0x00` started, `+0x04` talking): `voip_start(peer)` starts EA's voice library on the peer (6,000, 6,000), its volume from gp+0x320; below 10 the headset is muted, else the talk is on when the option (bit 18 of `0x535010`) is. `voip_stop`, `voip_talk_on`, `voip_talk_off`, `voip_set_volume` (also kept in gp+0x320), `voip_set_param`, `voip_headset_flags` (the login's 0x100).

## The event classes

All derive from the `NetEvent` base (vtable `0x480C20`: `+0x0C` the deleting destructor, `+0x14` a copy, which the front end uses to queue an event). Codes and payloads: the base (any code), 0x102 with a reason (`0x480C00`), 0x103 the buddy server's error (`0x480BE0`), 0x116 a `NetErrorEvent` (`0x480BC0`), 0xDE a `ChatEvent` (`0x480BA0`, two strings), 0xE2 the news (`0x480B80`, a string), 0x102 `tooy` with the age (`0x480B60`), 0x102 `lock` with two strings (`0x480B40`); the rest in [paths-input-2.md](paths-input-2.md). **The 0x103 class's copy builds a plain 0x102 error** with the buddy server's code, so the front end, which queues copies, sees the buddy server's failure as a network error 0x102.

## Corrections to other docs

- [network.md](network.md), *The race report*: the command is `rank`; `REPT` is the field naming the reporting persona. The stats come from the two records at `0x534860` and `0x53490C` (word indices above), with the host as player 0 on both consoles.
- [network.md](network.md), *From the lobby to the race*: a `NetEvent`'s second word is its vtable, not data; the payload follows it.
- [network.md](network.md), *Open questions*: `0x534534` is the ranked flag; it is set by the challenge screens and the quick match from their Ranked choice ([fe-screens-3.md](fe-screens-3.md)), sent with a challenge, and makes the set-up exchange send equal attributes (40).
- [fe-screens-2.md](fe-screens-2.md), *Corrections*: in `0x262D40` the 600 is an argument of the library's roster call (every roster change passes it), not a wait of 600 ticks; the temporary entry is removed at once when no message from it waits. The challenger also gets a `decline`.
- [fe-screens-2.md](fe-screens-2.md), the error popups: a buddy-server failure (event 0x103) reaches the front end as a 0x102 network error, because the 0x103 class's copy builds a 0x102 event.

## Open questions

- What gp+0x868 is (the shared login's format answers 22 when it's set).
- Who fills the stats records `0x534860`/`0x53490C` that the report sends.
- What the receiving console does with the opponent's attributes at `0x5349D8` (40 each in a ranked game) and whether a ranked game equalises the local rider's too.
- `lobby_on_kind0`'s library call (`0x3E8BB8`) and the persona store's (`0x3E69F0`/`0x3E6D08`/`0x3E6E00`) meaning in the library.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x255298` | `vidtex_unit_static_init` | read | `.ctors` (`0x43CA74`): the previous unit's static initialiser `0x254938(1, 0xFFFF)`. |
| `0x2552B8` | `chan_base_construct` | read | The channel base: vtable `0x480C90`, open and error cleared. |
| `0x2552D8` | `chan_base_delete` | read | Its deleting destructor (vtable put back, freed on bit 0). |
| `0x255308` | `chan_base_open` | read | `+0x00` = 1, `+0x04` = 0. |
| `0x255318` | `chan_base_close` | read | Clears both when open. |
| `0x2559F8` | `comm_read_configs` | read | The network configurations (at most 10) into `0x536190`, the count to gp−0x24C; returns 1. |
| `0x255B88` | `dnas_authenticate` | read | The debug path's blocking DNAS run: made, loaded (language 0), ticked with a 1-tick sleep until state 3, started, ticked until 5, freed and deleted. |
| `0x255C60` | `net_open_overlay_big` | read | Opens `data/config/slesovf.big` (priority 100), the handle to gp−0x234. |
| `0x255C90`, `0x255D00` | `dnasman_construct`, `dnasman_clear` | read | The DNAS wrapper's fields zeroed, the read −1. |
| `0x255CB8`, `0x255D28` | `dnasman_delete`, `dnasman_destruct` | read | Deleting destructor; the destructor does nothing. |
| `0x255D30` | `dnasman_load` | read | The language kept, state 1, the overlay buffer and its read. |
| `0x255DA8` | `dnasman_start_auth` | read | The parameter block filled and the library started; state 4. |
| `0x255E80` | `dnasman_free` | read | Frees the two buffers. |
| `0x255ED0` | `dnasman_tick` | read | Runs states 1, 2, 4. |
| `0x255F38` | `dnasman_tick_overlay` | read | The overlay read: given to the library, `CONFIG.DAT` read; state 2. |
| `0x255FE8` | `dnasman_tick_authdata` | read | The data read and unscrambled (XOR `AB 48 89 23`); state 3. |
| `0x2560B8` | `dnasman_tick_auth` | read | The library done: its result and error texts; state 5. |
| `0x2561C0` | `dsockchan_delete` | read | Vtable `0x480C40`, closed, the base's delete. |
| `0x2562B8` | `dsockchan_send` | read | Above. |
| `0x2563D0` | `dsockchan_open` | read | Above. |
| `0x256470` | `dsockchan_close` | read | The base closed, the link and socket freed, state 0. |
| `0x256530` | `dsockchan_poll_accept` | read | State 1 → 2 once a link is made. |
| `0x256580` | `dsockchan_poll_link` | read | The 30 s silence, the link's loss, the smoothed latency. |
| `0x256688`, `0x2566B0` | `dirty_mem_alloc`, `dirty_mem_free` | read | DirtySock's memory hooks (`RpcAlloc`). |
| `0x257C60`, `0x257C90` | `gamecomm_packet_alloc`, `gamecomm_packet_free` | read | 0xF0-byte packets. |
| `0x258FB0` | `lobby_tag_set_escaped` | read | A string field, back-quoted when it starts with `'`. |
| `0x259038` | `lobby_tag_get_unescaped` | read | A string field with a leading back-quote dropped. |
| `0x2590B8` | — | read | Empty: the lobby library's default callback. |
| `0x2590C0`, `0x2590E0` | `lobby_room_compare`, `lobby_user_compare` | read | The two lists' sort: names without case (`+0x1C`, `+0x08`). |
| `0x259128`, `0x259190` | — | read | No reference: compare two entries by the first number of their `+0x28` list, descending and ascending. |
| `0x259350` | `lobby_delete` | read | Disconnects, destroys the strings and the event list; freed on bit 0. |
| `0x2595D0` | `lobby_on_kind0` | read | The library's kind-0 callback: a library call on the lobby object. |
| `0x2595F0` | `lobby_on_status` | read | `disc`: 0x115, the disconnection flag, the peer closed (2) when live. |
| `0x2596D8`, `0x259788` | `lobby_on_users`, `lobby_on_list2` | read | Post 0xE0, 0xE1. |
| `0x259838` | `lobby_on_message` | read | Chat, broadcasts and the challenge messages (above). |
| `0x25A378`, `0x25A420` | `lobby_open_persona_store`, `lobby_close_persona_store` | read | A library object keyed by the product and my persona (`+0xF4`). |
| `0x25A458` | `lobby_persona_lookup` | read | A value from it by key, or the default. |
| `0x25A4A0` | `lobby_make_lists` | read | The room, user and third lists; the boards' words −1. |
| `0x25A578` | `lobby_release_boards` | read | The 29 board lists released. |
| `0x25A5D8` | `lobby_release_lists` | read | The three lists, the boards, the name lookup. |
| `0x25A670` | `lobby_api_create` | read | Above. |
| `0x25A7C0` | `lobby_api_destroy` | read | Lists released, the library object destroyed. |
| `0x25A808` | `lobby_send_chat` | read | `mesg` with `TEXT`. |
| `0x25A868` | `lobby_post_chat` | read | A `ChatEvent` 0xDE (name, text). |
| `0x25A978` | `lobby_tick` | read | Above. |
| `0x25B3B0` | `lobby_shutdown` | read | Disconnects and deletes the lobby; shuts the game comm down if there is one. |
| `0x25B400` | `lobby_connect` | read | Above. |
| `0x25B570` | `lobby_on_connected` | read | Above. |
| `0x25B6F0` | `lobby_create_account` | read | Above. |
| `0x25B970` | `lobby_take_suggestions` | read | `OPTS` split at commas into four strings. |
| `0x25BA58` | `lobby_on_account` | read | Above. |
| `0x25BC40`, `0x25BDE8` | `lobby_edit_account`, `lobby_on_edit` | read | Above. |
| `0x25BF08`, `0x25C000` | `lobby_lost_account`, `lobby_on_lost_account` | read | Above. |
| `0x25C120`, `0x25C218` | `lobby_lost_password`, `lobby_on_lost_password` | read | Above. |
| `0x25C338` | `lobby_login` | read | Above. |
| `0x25C5A0` | — | read | No reference: while logging in, cancels the request. |
| `0x25C5D0` | `lobby_on_login` | read | The personas (up to 4), the account's e-mail and choices, `CPAT`; 0xD4. |
| `0x25CA50` | `lobby_select_persona_index` | read | `lobby_select_persona` with persona i. |
| `0x25CA78`, `0x25CBD8` | `lobby_select_persona`, `lobby_on_persona` | read | Above. |
| `0x25CD08`, `0x25CD70` | `lobby_go_online`, `lobby_on_online` | read | Above; my stats and rank kept, the news asked. |
| `0x25CEE0`, `0x25D000` | `lobby_create_persona`, `lobby_on_create_persona` | read | The name put in the next slot; counted on success. |
| `0x25D150`, `0x25D260` | `lobby_delete_persona`, `lobby_on_delete_persona` | read | The later personas moved down. |
| `0x25D3E8` | `lobby_on_rooms` | read | Posts 0xDF. |
| `0x25D498` | `lobby_peek_room` | read | `peek` with room i's name (empty for −1). |
| `0x25D528`, `0x25D588`, `0x25D620` | `lobby_join_room_index`, `lobby_join_room`, `lobby_on_join` | read | Above; the room's name kept at `+0x84`, released on failure. |
| `0x25D7B8` | `lobby_room_name` | read | `+0x84` when there is a library and it isn't empty, else null. |
| `0x25D7E8`, `0x25D8A8` | `lobby_create_room`, `lobby_on_create_room` | read | Above. |
| `0x25DA30` | `lobby_ping_user` | read | Above. |
| `0x25DA90` | `lobby_ping_first_user` | read | The user list's first entry pinged. |
| `0x25DB08` | `lobby_on_ping` | read | 0xE5 with the name and the time. |
| `0x25DC28`, `0x25DCC0` | `lobby_report_abuse`, `lobby_on_report_abuse` | read | Above. |
| `0x25DDF0`, `0x25DE60` | `lobby_request_news`, `lobby_on_news` | read | Above. |
| `0x25E070` | `lobby_show_board` | read | A board chosen: fetched again (100 entries from 0) when more exist than are known, else 0xE1. |
| `0x25E148`, `0x25E2B8` | `lobby_request_snap`, `lobby_on_snap` | read | Above; the board's size = start + range. |
| `0x25E3F8`, `0x25E518` | `lobby_find_user`, `lobby_on_user` | read | Above: persona, room, online, address, rank, stats. |
| `0x25E7C8`, `0x25E828` | `lobby_query_user`, `lobby_on_user_info` | read | No caller: `onln` for a persona; its reply posts 0x10D (three 32-byte strings `M`, `N`, `A`, `P`, `F`, the stats and rank). |
| `0x25EB48`, `0x25EC00`, `0x25ED58` | `lobby_quick_match`, `lobby_cancel_quick_match`, `lobby_on_quick_match` | read | Above. |
| `0x25EE48`, `0x25EE78`, `0x25EEA8` | `lobby_room_count`, `lobby_room_name_at`, `lobby_room_locked` | read | The room list: count, name (`+0x1C`), password flag (`+0x0A` bit 0). |
| `0x25EED8`, `0x25EF08`, `0x25EF70` | `lobby_user_count`, `lobby_user_name`, `lobby_user_flag` | read | The user list: count, name (`+0x08`, `" "` past the end), flag (`+0x04` bit 21). |
| `0x25EFB0` | `lobby_user_stats` | read | A user's rank, wins, games, third stat and a number. |
| `0x25F060`, `0x25F0B0` | `lobby_board_count`, `lobby_board_entry` | read | The board shown: entries; an entry's two numbers. |
| `0x25F158` | `lobby_in_room` | read | The library's `room` attribute isn't empty. |
| `0x25F1A0`, `0x25F1E8` | `lobby_challenge_index`, `lobby_challenge` | read | Above. |
| `0x25F350` | `lobby_abort_challenge` | read | Above. |
| `0x25F468` | `lobby_leave_game` | read | In a game: `chal` with `PERS` `*`, idle; posts the code given. |
| `0x25F580` | `lobby_chal_clear` | read | `chal` empty; idle. |
| `0x25F5C8` | `lobby_on_chal` | read | Above. |
| `0x25F770`, `0x25F7F8` | `lobby_chal_host`, `lobby_chal_guest` | read | Above. |
| `0x25F880` | `lobby_accept_challenge` | read | Above. |
| `0x25F8A8` | `lobby_send_private` | read | Above; the reply ignored (`0x25F948`, empty). |
| `0x25F948` | — | read | Empty reply callback. |
| `0x25F950`, `0x25F970` | `lobby_send_decline`, `lobby_send_abort` | read | `decline` to a name; `abortChal` to `+0x98`. |
| `0x25F998` | `lobby_send_lockchal` | read | `lockChal`, the state given, 0x110, 20 s. |
| `0x25FA78` | `lobby_send_report` | read | Above. |
| `0x260990` | `lobby_on_report` | read | Above. |
| `0x260B78` | `lobby_error_text` | read | Debug: `Duplicate`, `Timeout` or `Unknown Error Code %08x '%c%c%c%c'`. |
| `0x260C38` | `lobby_reset_account_form` | read | Above. |
| `0x260D30` | `buddy_shutdown` | read | The login cleared, messages deleted, disconnected, deleted. |
| `0x260D80` | `buddy_clear_login` | read | Name, persona, password emptied; port −1. |
| `0x260D98` | `buddy_clear_messages` | read | Every message deleted. |
| `0x260DF8` | `buddy_add_senders` | read | Each waiting message's sender not on the roster added as temporary. |
| `0x260F70` | `buddy_connect` | read | Above. |
| `0x2610F0` | `buddy_reconnect` | read | With a port and not connecting. |
| `0x261130` | `buddy_disconnect` | read | Above. |
| `0x261188` | `buddy_online` | read | Above. |
| `0x2611B8` | `buddy_tick` | read | Above. |
| `0x261210` | `buddy_make_api` | read | Above; its message callback `buddy_on_message`. |
| `0x261258` | `buddy_release` | read | Challengers declined and deleted; the library object freed. |
| `0x2612F0` | `buddy_on_status` | read | Above. |
| `0x261498` | `buddy_on_roster` | read | The roster's end the first time: senders added, 0x107; else 0x106. |
| `0x2615E8`, `0x261698` | `buddy_on_added`, `buddy_on_removed` | read | Post 0x10A, 0x10B. |
| `0x261748` | — | read | Empty: a sent message's reply. |
| `0x261750` | `buddy_on_message` | read | Above. |
| `0x2619F8` | `buddy_store_message` | read | Above. |
| `0x261C20` | `buddy_set_kind` | read | Above. |
| `0x261E00` | `buddy_add` | read | Above. |
| `0x261FA8`, `0x262018` | `buddy_count_permanent`, `buddy_count_temporary` | read | Roster entries without and with bit 20. |
| `0x262088`, `0x2620B8` | `buddy_is_buddy`, `buddy_is_buddy_at` | read | By name, by index (bit 2). |
| `0x2620D8`, `0x262108` | `buddy_is_blocked`, `buddy_is_blocked_at` | read | By name, by index (bit 9). |
| `0x262128`, `0x262160` | `buddy_is_temporary_at`, `buddy_is_temporary` | read | Bit 20. |
| `0x262190`, `0x262220` | `buddy_find`, `buddy_find_nocase` | read | A name's roster index (−1). |
| `0x2622C0`, `0x2622F0` | `buddy_roster_count`, `buddy_roster_entry` | read | The roster's count; entry i (null below 0 or above the count; the count itself passes to the library). |
| `0x262348`, `0x262380` | `buddy_entry_if_buddy`, `buddy_entry_if_blocked` | read | Entry i when bit 2 (bit 9) is set. |
| `0x2623B8` | `buddy_send_message` | read | Above. |
| `0x262490`, `0x2625E8` | `buddy_set_presence`, `buddy_presence_state` | read | Above. |
| `0x262660` | `buddy_message_count` | read | The messages held. |
| `0x262678`, `0x262730` | `buddy_message_count_at`, `buddy_message_count_from` | read | Messages from roster entry i, from a name. |
| `0x262760` | `buddy_has_message_from` | read | Any message from a name. |
| `0x2627D8` | — | read | No reference: whether any message is held. |
| `0x262818` | `buddy_add_challenger` | read | Above. |
| `0x262B48` | `buddy_challenger_index` | read | A name's challenger index (without case). |
| `0x262BE8` | `buddy_drop_temporary` | read | Above (the challenger is taken off the list but not deleted). |
| `0x262D40` | `buddy_remove_challenger` | read | Above. |
| `0x262E50` | `buddy_is_challenger` | read | A name among the challengers. |
| `0x262F08` | — | read | No reference: the same by a string object. |
| `0x262F98` | `buddy_find_challenger` | read | A name's challenger record. |
| `0x263030` | `buddy_challenger_at` | read | Challenger i. |
| `0x263060`, `0x2630F0` | `buddy_is_online_at`, `buddy_is_online` | read | Presence bit 0, or temporary. |
| `0x263120`, `0x2631B8` | `buddy_in_game_at`, `buddy_in_game` | read | Their presence's `S` is my resource (playing SSX 3). |
| `0x2631E8` | `buddy_roster_compare` | read | The roster's sort: names without case, empty ones last. |
| `0x263228` | — | read | No reference: removes a given message (searches from one past the end). |
| `0x2632D0` | `buddy_remove_message` | read | Message i deleted. |
| `0x263358` | `buddy_message_at` | read | Message i. |
| `0x263388`, `0x2633A0` | `net_watch_construct`, `net_watch_delete` | read | Above. |
| `0x263418` | `net_watch_disconnect` | read | Above. |
| `0x2636C0`, `0x2636D8` | `net_peer_construct`, `net_peer_delete` | read | Above. |
| `0x2638D0` | `net_peer_close` | read | Above. |
| `0x263DC0` | `setupman_destroy` | read | Deletes gp+0x2F4. |
| `0x263DE8` | `setupman_construct` | read | Above; state 1. |
| `0x263E60` | `setupman_delete` | read | Packets freed, state 1, freed on bit 0. |
| `0x264688`, `0x2646B8` | `setupman_packet_alloc`, `setupman_packet_free` | read | 0xF0-byte packets. |
| `0x2646D8` | `setupman_receive` | read | The next message's payload copied out; its length. |
| `0x264780` | `setupman_pump_in` | read | Channel packets into the ring (31 at most). |
| `0x264848` | `setupman_flush` | read | The queue sent while the channel takes it. |
| `0x264910` | `setupman_send` | read | Above. |
| `0x2649E0` | `setupman_send_rank` | read | Kind 0x10 with my lobby rank. |
| `0x264A18`, `0x264AA8` | `setupman_take_local`, `setupman_take_remote` | read | Above. |
| `0x264B78` | `setupman_send_pick` | read | Above. |
| `0x264D40` | `setupman_pick_local` | read | Client: kind 3; host: the state on, my pick taken, kind 2, 0xF4. |
| `0x264E68` | `setupman_unpick_local` | read | Kind 5 (client) or 4 (host), rider −1. |
| `0x264EB8`, `0x264FB8` | `setupman_on_pick_a`, `setupman_on_pick_b` | read | The other's pick taken (with or without its attributes), kinds 1 and 3, events 0xF3 and 0xF5. |
| `0x2650C0` | `setupman_on_unpick` | read | State 3 → 2; 0xF7. |
| `0x265180`, `0x265290` | `setupman_send_option`, `setupman_send_option2` | read | Kinds 7/6 and 9/8; events 0xFB, 0xFC. |
| `0x2653B0`, `0x265428` | `setupman_send_ready`, `setupman_send_unready` | read | Above. |
| `0x265490` | `setupman_leave` | read | Above. |
| `0x2655A8`, `0x2655E0` | `sharedlogin_create`, `sharedlogin_destroy` | read | gp+0x2F8. |
| `0x265608`, `0x265630`, `0x265678`, `0x2656E8` | `sharedlogin_construct`, `sharedlogin_delete`, `sharedlogin_init`, `sharedlogin_term` | read | The library given the callbacks; the card device made; undone. |
| `0x265710`, `0x265760` | `sharedlogin_use_port`, `sharedlogin_card_space` | read | Card device methods `+0x2C` (when idle) and `+0xA4`. |
| `0x265790` | `sharedlogin_update` | read | Above. |
| `0x2659D8`, `0x265A30`, `0x265A60`, `0x265A90` | `sharedlogin_card_unformatted`, … | read | Card device methods: usable and not formatted; `+0x17C`; changed (`+0x1FC`); not usable. |
| `0x265AC0`, `0x265B68`, `0x265BA8`, `0x265BF0`, `0x265C28` | `sharedlogin_start_*` | read | The jobs' starts (states 3, 7, 11, 15, 19). |
| `0x265B18`–`0x265B58` (5) | `sharedlogin_ask_*` | read | Ask for a job: states 2, 6, 10, 14, 18. |
| `0x265C40`, `0x265C90` | `sharedlogin_set_name`, `sharedlogin_set_password` | read | Above. |
| `0x265CE0`–`0x266278` (16) | `sharedlogin_cb_*` | read | The card callbacks (table `0x442618`, which also holds `0x266070`, not a function in the coverage map) and the poll (`0x266080`). |
| `0x2662A0` | `sharedlogin_map_error` | read | Card errors −2…−8 by operation to the library's codes. |
| `0x266450`, `0x266488` | `tib_mem_alloc`, `tib_mem_free` | read | Above. |
| `0x2664B0`, `0x2664E8`, `0x266510`, `0x266578` | `usbkb_create`, `usbkb_destroy`, `usbkb_construct`, `usbkb_delete` | read | Above (`usbkb_destroy` has no caller). |
| `0x2665D0` | `usbkb_on_connect` | read | Above. |
| `0x2668D0` | `usbkb_read_key` | read | Above. |
| `0x2669C8`, `0x266A00`, `0x266A28`, `0x266A38` | `voip_create`, `voip_shutdown`, `voip_construct`, `voip_delete` | read | gp+0x31C. |
| `0x266A80`, `0x266B20` | `voip_start`, `voip_stop` | read | Above. |
| `0x266B58`, `0x266BB0`, `0x266BF8` | `voip_talk_on`, `voip_talk_off`, `voip_talk_toggle` | read | Talk on (volume ≥ 10), off; the toggle has no caller. |
| `0x266C30`, `0x266C60`, `0x266C80`, `0x266CB8` | `voip_status`, `voip_headset_flags`, `voip_set_volume`, `voip_set_param` | read | Library queries and settings (`voip_status` has no caller). |
| `0x266CE8` | — | read | No reference: an empty variadic function (a print stub). |
| `0x266DF0` | — | read | No reference: frees a circular list's nodes. |
| `0x266E50`, `0x266FF0` | `vector_insert_ptr_messages`, `vector_insert_ptr_challengers` | read | A pointer vector's insert, doubling the capacity. |
| `0x267190` | `net_unit_static_init` | read | The unit's static initialiser (`0x269BC8`, with 1 and 0xFFFF): header constants copied in, vectors and matrices of 1.0, 0.5 and gp−0x4B78… words at `0x4D2638`–`0x4D29B4`, and the words gp+0x2068…+0x20E0 (−1, 0, then 0x101 … 0xD0D). |
| `0x267AD0` | `chan_base_close_thunk` | read | The base vtable's close. |
| `0x267AF0`–`0x267B20` (6) | — | read | The base channel's other methods: nothing, 0, 1/60, 0, 0, 0. |
| `0x267B28`, `0x267B38` | `dsockchan_connected`, — | read | `+0x0C` = 2; returns 1. |
| `0x267B40`, `0x267B70` | `netevent_delete`, `netevent_copy` | read | The base event. |
| `0x267BC0`–`0x267FD0` (13) | — | read | The event classes' destructors (strings released) and copies (above). |

## For the port

- **Nothing here runs in an offline race.** The lobby, the buddy server, DNAS, the shared login and voice chat only run in the online front end; the USB keyboard only feeds the front end and the debug menu.
- **The link's latency** that sizes the input sync's lead ([network.md](network.md), *Lockstep input*) is `dsockchan_poll_link`'s: smoothed as `(old × 4 + min(ping_ms × 0.001, 1)) × 0.2`, 1/60 s before any measurement; 30 s without a packet times the link out.
- **A ranked online race sends equal rider attributes (40 for all seven)** over the set-up exchange, and the opponent's attributes come from the other console (`0x5349D8`), not from the local stats; an unranked one sends the rider's real stats. A port with online play would have to carry them.
- **The challenge carries the build tag `EU_R_F004`**; a different tag is refused (`badversion`), as the game comm's handshake also refuses. Online play between the port and the original would need the same tag and the same message formats.
