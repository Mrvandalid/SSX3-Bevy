# Online play, the debug menus and tools

Three areas read together (PLAN.md Phase A, first pass, 2026-10-06): `0x254000`–`0x268000` (`network`, 411 functions), `0x248000`–`0x254000` (`debug`, 148) and `0x2C8000`–`0x2D0000` (`tools`, 171). Read in full: what keeps two consoles in step during an online race (the game comm object, its handshake, the input sync, the desync check, pauses and timeouts), the connection's state machine, the debug menus and the values they bind, the debug menu framework's core, and the Huffman encoder's top. Skimmed by families: the lobby, account, buddy, voice, DNAS and shared-login code (EA's servers are gone; only what they change locally matters), the framework's item methods, a block heap and the video texture that share these areas. The front end's online screens are in [frontend-online.md](frontend-online.md) and [frontend.md](frontend.md); the input sync object itself sits in the gameflow area ([gameflow.md](gameflow.md)) and is read here because it is the other half of the game comm.

## Where the code runs

- **`game_tick_due`** (`0x227EE0`, each logic tick with a pad sample): `comm_tick` (`0x2554F8`) when the comm system exists, and `usbkb_poll` (`0x266610`) when the USB keyboard object exists (not the replay, as [main.md](main.md) has it).
- **`gamemodule_tick`** (`0x2306A8`): `gamecomm_tick` (`0x256BB0`) first; online, `inputsync_step` (`0x237290`) after the streaming wait; the state machine only when `inputsync_ready` (`0x237828`) says so; and the world only when `inputsync_take` (`0x2378A0`) delivered this tick's inputs (below). `0x3F3E88` (EA's library: the connection's idle step, DirtySock's `NetConnIdle`) at the end; `comm_tick` calls it too.
- **The front end**: `femodule_tick` runs the lobby's tick (`0x25A978`) and two objects in the front end module: the connection watcher at `+0xB5AB0` (`net_watch_online_tick`, `0x263550`) and the peer connection at `+0xB5ABC` (`net_peer_tick`, `0x263A18`).
- **The race's states** call the game comm at fixed points: the load (`gamecomm_sync_at_load`, the start barrier `gamecomm_wait_ready`), the countdown (`gamecomm_countdown_begun`), the race state's enter and leave (`gamecomm_race_begun`, `gamecomm_race_ended`), `race_retire_players` (`gamecomm_local_finished`), the pause menu (`gamecomm_send_pause`, `gamecomm_send_unplug_pause`), `race_leave` (`gamecomm_leave_race`), and the race clock's checksum every 60 ticks (`gamecomm_check_sync`, [race.md](race.md)).

**The singletons:**

| Global | Object | Size | What |
|---|---|---|---|
| gp−0x250 (`0x4A2820`) | `cCommSystem` | 0x34 | the console's network connection and the one peer channel |
| gp−0x21C (`0x4A2854`) | `cGameComm` | 0x5F0 | the race between two consoles |
| gp−0xB0 (`0x4A29C0`) | `LobbyMan` | 0x300 | EA's lobby server (`ps2ssx04.ea.com`) |
| gp+0x250 (`0x4A2CC0`) | `BuddyMan` | 0xF0 | EA Messenger: buddies, presence, private messages |
| gp+0x2F4 (`0x4A2D64`) | `cSetupMan` | 300 | the pre-race exchange between the two consoles |
| gp+0x2F8 (`0x4A2D68`) | `cSharedLoginMan` | 8 | EA's shared account file on the memory card |
| gp+0x318 (`0x4A2D88`) | `cUsbKeyboard` | 0x464 | USB keyboards |
| gp+0x31C (`0x4A2D8C`) | `cVoipMan` | 8 | voice chat (the headset) |

**The session's words** (the back end's Network interface block at `0x534530`, [backend.md](backend.md)): `0x534530` networked (1 once the peer connection starts), `0x534534` a session flag (with it, the lobby's game has no AI riders: `0x5302D0 |= 0x1C0` and the race set-up's AI off), `0x534538` this console hosts, `0x53453C` the port (3658), `0x534540` the agreed latency in seconds (from the handshake).

## The connection (`cCommSystem`)

`comm_init` (`0x255398`): a lock, a pool of 256 blocks of 0xFC bytes (tag `Comm pool`), one channel slot, the configuration index −1, state 1, then `NetConnStartup` (EA's DirtySock). `comm_connect(n)` (`0x255A28`) starts configuration n (read by `0x2559F8` into `0x536190`, 0x100 bytes each from `+0x80`) with a 9,000-tick (150 s) timeout. **`comm_tick`** (`0x2554F8`), after `NetConnIdle`:
- **2, connecting**: unless `NetConnStatus('onln')` is already set, `NetConnConnect(config)` and state 3.
- **3**: once `onln` and `host` are set: state 4, a 1,800-tick timeout, the link type (`type`) at `+0x30` and **broadband (`bbnd` = 1) at `+0x2C`**; a `conn` status starting with `-` fails at once.
- **4**: once the console has an address (`NetConnStatus('addr')`): state 5.
- **5, online**: each channel's update (`dsockchan_update`).
- A timeout reaching 0 fails with `time` (`comm_fail`: state 6, the reason at `+0x28`).

**The channel** (`cDSockChannel`, vtable `0x480C40`): a DirtySock link opened by `comm_open_channel(address, port, host)` as `"%s:%d:%d"`: the host listens, the other connects (`dsockchan_connect`). Its frames carry a 4-byte header (byte 2 = 5, byte 3 the length; empty frames keep it alive). It keeps a latency estimate in seconds at `+0x10` (0.1 to start). `comm_channel_lost` (`0x255918`) is true on the comm's error or the channel's.

## From the lobby to the race

The lobby (`LobbyMan`) speaks EA's tagged-text protocol: each command and reply is a set of 4-letter fields (`NAME`, `PASS`, `PERS`, `ROOM`, …), each reply handler posts a `NetEvent` (8 bytes: a code and data, tag `NetEvent`, on the list at `LobbyMan+0xF0`), which `0x258F58` hands to the top front-end state's message method ([frontend.md](frontend.md): 0xDC opens the lobby, 0xEF the online main menu, 0x102 a network error, 0x105 online, 0x113 the peer lost, 0x115/0x116 disconnected).

**A game's start** (`lobby_on_game_start`, `0x259EF8`, the server's start message): `NAME`, `SELF`, `HOST`, `OPPO`, `AUTH`, `WHEN`, `P1` (the course), `P2` (the event), `FROM`, `ADDR` (the two consoles' addresses), `SEED`. This console hosts when `SELF` is `HOST`. P2 and P1 set the race's kind and type (`newrace_set_kind`, `newrace_set_type`): P2 0 → kind 0 type 0 (kind 5 type 4 on courses 14–16), 1 → kind 1 type 1 (kind 6 type 5 on courses 14–16), 2 → kind 3 type 2, 3 → kind 2 type 3; the course goes to `0x535608`. Then `lobby_start_game` (`0x258B70`) gives the Network interface the opponent's name and calls **`net_peer_connect`** (`0x263708`): two humans, slot 0 this console's character and slot 1 none, `0x534530` = 1, the default latency, port 3658, the host flag; the channel to the peer's address (`%d.%d.%d.%d`); voice chat when the option (bit 18 of `0x535010`) is on.

**`net_peer_tick`** (`0x263A18`, the front end's `+0xB5ABC`): while connecting, a countdown (gp−0x1F4) or a lost link fails it (`0x2638D0`); once connected, **`cSetupMan`** is made and started; it exchanges 20-byte messages (a kind and four words) over the same channel: the riders' characters (`setupman_send_character`), readiness (kind 0xF ends it: state 13), the other side leaving (0xF8, 0xFA: state 11, failed); the handlers sit in `0x268D30`–`0x269A18` ([system.md](system.md)). At state 13: the set-up manager and the lobby session close, the buddy presence says "playing", the characters are committed, **`cGameComm` is made on the channel** with the host flag, and the next mode is `cPreGameLoadScreen` (the race's load, [gameflow.md](gameflow.md)).

## The game comm (`cGameComm`)

**Packets** (at most 0xF0 bytes): byte 0 the channel, a word at `+2` the length with the 4-byte header, then the payload (at most 236 bytes). Incoming packets go into one ring per channel (32 deep, `+0x144` + 0x88 × channel); outgoing ones are sent at once or queued (32, `+0x364`). **The four channels:**

| Channel | Carries |
|---|---|
| 0 | each console's pad samples (the input sync, below); any packet on it resets the stall counters |
| 1 | text: the in-race quick messages (`gamecomm_send_text`, from the overlays `0x210E38`…) |
| 2 | blocks for the handshake, in chunks of 236 bytes (`gamecomm_send_block`, `gamecomm_receive_block`) |
| 3 | control messages of 12 bytes: a kind, then two words |

**Control messages** (`gamecomm_read_control`, `0x257A70`):

| Kind | Sent by | Meaning; what the receiver does |
|---|---|---|
| 0 | `gamecomm_send_pause(1)` | the other paused: `+0x78` = 1, its pauses counted (`+0x50`); a 61 s timeout (3,660 ticks) unless this console is paused too (then both paused, `+0x3F8`) |
| 1 | `gamecomm_send_pause(0)` | the other resumed: flags cleared, the 30 s timeout or the resume grace |
| 2 | `gamecomm_send_unplug_pause` | the other paused because a pad was unplugged: counted (`+0x58`) |
| 3 | `gamecomm_wait_ready` | the other has loaded (`+0x3F4`) |
| 4 | `gamecomm_check_sync` | the other's checksum: its tick and value (below) |
| 5 | `gamecomm_send_quit` | the other quit: `+0x88`, its quit time, the session no longer live |

**Fields:**

| Field | |
|---|---|
| `+0x00` | live (a peer to talk to) |
| `+0x04`, `+0x08` | ended; the end overlay's countdown |
| `+0x0C` | desynced |
| `+0x10`, `+0x14` | this console quit; the other quit |
| `+0x18`, `+0x1C`, `+0x20` | the end recorded: whether it came before the race's end, the step, the reason mask (below) |
| `+0x24`, `+0x28` | this console's end reason, the other's (2 too many pauses, 3 too many unplugs, 1 the flag at gp+0xDF8, 4 a pad unplugged at the end) |
| `+0x2C` | timed out |
| `+0x34`, `+0x38`, `+0x3C` | seconds since boot at the race's start, its end, the other's quit |
| `+0x40` | sending inputs and checksums (from creation to the race's end) |
| `+0x44` | this console hosts |
| `+0x48` | this console's riders have finished |
| `+0x4C`, `+0x50`, `+0x54`, `+0x58` | pauses: this console's, the other's; unplug pauses: this console's, the other's |
| `+0x5C`, `+0x60`, `+0xA8` | ticks without a channel-0 packet (three counters with different resets) |
| `+0x64`, `+0x68` | the pause menu's timers (1,800 and 3,600 ticks, set by `ov_open_pause`) |
| `+0x6C` | the comm system's channel |
| `+0x70` | the handshake's step (0–14; 15 after the race) |
| `+0x74`, `+0x78` | this console paused, the other paused |
| `+0x7C`, `+0x80` | the countdown has begun; racing |
| `+0x84` | stalled (60 ticks without the other's input) |
| `+0x94` | the timeout (ticks) |
| `+0x98` | the HUD message shown: 0 none, 1 the other paused, 2 waiting |
| `+0xB0`, `+0xB4` | the lag meter (float); stalls counted |
| `+0xB8`–`+0xD0`, `+0x138`–`+0x140` | the ping: tries, their ids, the wait, answered, the socket |
| `+0xD4` | the host's block: the game's random state (24 bytes), `+0xEC` its broadband flag, `+0xF0` its build tag |
| `+0x100` | the client's block: `+0x100` its broadband flag, `+0x104` its build tag |
| `+0x114`, `+0x118`, `+0x11C` | the host's latency, the client's, the agreed one |
| `+0x120` | **the input hold**: 2 ticks when both consoles are on broadband, else 3 |
| `+0x124`–`+0x130` | the block being received, sent (pointer, bytes left) |
| `+0x3EC`, `+0x3F0` | the packed set-up buffer and its size |
| `+0x3F4`, `+0x3F8`, `+0x3FC` | the other is ready; both paused; the resume grace (ticks) |
| `+0x400`–`+0x40C` | the checksum exchange: sent, received, this console's tick, the other's |
| `+0x410`, `+0x500` | sixty checksums each: this console's, the other's, by second |

### The handshake (`gamecomm_tick`, steps `+0x70`)

Each step either starts a transfer and moves on, or waits for it. **The host is player 0 on both consoles and the client player 1.**

| Host | Client |
|---|---|
| 0 → 1: send its block (`+0xD4`, 0x2C bytes) | 0 → 3: receive it |
| 2: wait; 3: receive the client's block (`+0x100`, 0x14 bytes) | 4: wait; 1: send its block; 2: wait |
| 4: wait; 5: pack slot 0's set-up and character (`BENetworkInt`, `0x14E2C8`) and send it | 7: receive it; 8: wait, unpack into slot 0 (`0x14E5C8`) |
| 6: wait; 7: receive the client's; 8: wait, unpack into slot 1 | 5: pack slot 1 and send it; 6: wait |
| 9: send its latency (`+0x114`); 10: wait | 11: receive it; 12: wait |
| 11: receive the client's (`+0x118`); 12: wait | 9: send its latency; 10: wait |
| 13 → 14 | 13 → 14 |

Odd steps re-arm a 30 s timeout. Step 14 sets the agreed latency (`gamecomm_agree_latency`: the larger, at least one tick, 1/60 s) and a 60 s timeout, and from then on `gamecomm_watch_stall` runs each tick.

**Every tick** (`gamecomm_tick`), before the handshake's step: the ping's replies (when one is outstanding); **the lag meter** `+0xB0` loses 0.15 (not below 0); the resume grace counts down; the HUD message (`gamecomm_hud_message`); the pause timers; then the link check (`gamecomm_check_link`), incoming and outgoing packets, the block transfers and the control messages, and the link check again.

### The sync at the race's load (`gamecomm_sync_at_load`, `0x257F20`)

From the GameModule's load ([gameflow.md](gameflow.md)): the set-up buffer is allocated; the client copies its own character into slot 1 (`0x147318`, `0x1472C8`), each console packs and unpacks its own slot (so its own copy matches what it sends), writes its build tag (`EU_R_F004`) and broadband flag into its block, and **saves the game's random state into `+0xD4` (`rand_save`; on the client the host's block overwrites it in the handshake)**. The handshake then runs to step 14, one tick at a time with a 1-tick sleep. After it (unless the session ended): the Network interface commits the unpacked set-ups (`0x14EA90`); **`rand_restore(+0xD4)`: on the host its own state, on the client the host's; then one `rand()` seeds the race generator (`race_rng_seed`)**; `0x534540` = the agreed latency; the hold `+0x120` = 2 when both blocks say broadband, else 3. **Both consoles compare the two build tags (9 characters) and end the session when they differ.**

Then the start sequence runs and **`gamecomm_wait_ready`** (`0x258188`, the load's last online step) holds both consoles at a barrier: the host sends kind 3 and waits for the client's; the client waits for the host's, then sends its own (a 60 s timeout).

### Lockstep input (`InputSync`)

Built by the GameModule's load when networked (`inputsync_new`, `0x236F38`, 0x44 bytes, tag `InputSync`): **hold** = `+0x120` (2 or 3), **ring** = 60 samples, **lead** = (⌊(agreed latency + hold × 1/60) / (1/60)⌋ + 2) × hold samples. Its fields: `+0x00` the lead, `+0x04` the ring's size, `+0x08` the hold, `+0x0C` a tick counter, `+0x10` the pads (2), then per pad 24 bytes: the ring (100-byte samples), the read and write counts, the local pad's state (null for the remote pad), the synced pad (`InputPad`) the rider's controller reads ([gameflow.md](gameflow.md), `SyncedPad`).

**Each tick** (`inputsync_step`, once the handshake is at step 14):
- **The local pad**: while it holds fewer than lead + 1 − hold samples, every hold-th tick it takes the pad's state (the input count and each input's value), **quantises it** (`inputsync_pack`, `0x237A00`: a count byte, a 24-bit mask of the non-zero inputs, then one byte per non-zero input, value × 255; at most 28 bytes), unpacks the result back over the sample (`0x237AC0`), sends it on channel 0 and pushes it hold times. So both consoles use the same quantised values for the local player. Then the lead is re-measured: max(2, ⌊(the channel's latency + hold × 1/60) / (1/60)⌋) × hold, capped at the ring.
- **The remote pad**: while there is room, each channel-0 packet is unpacked and pushed hold times. With the link down, a neutral sample (24 inputs, all zero) is pushed instead.

**The game advances only on a tick when every pad has a sample** (`inputsync_ready`: the handshake done, not both paused, no resume grace, no ring empty): `gamemodule_tick` skips the state machine otherwise, and `inputsync_take` (`0x2378A0`) feeds one sample of each pad into its synced pad or reports none, in which case the world isn't stepped either (the paused path). So both consoles step the same ticks with the same inputs, in order; a late packet freezes both. **Input is sampled every second tick on broadband (30 Hz) and every third on a modem (20 Hz), each sample held**, and delayed by the lead.

For a port: online play would need the same scheme (rand state from the host, the race generator seeded from it, quantised inputs held for 2 or 3 ticks, a world that waits for both inputs); offline play is unaffected.

### The desync check (`gamecomm_check_sync`, `0x2589F8`)

The race clock ([race.md](race.md)) checksums the riders every 60 ticks and passes (tick, value). In the race state, or in PreRace with the GameModule's `+0x214` = 3, while live and not yet desynced: the value goes into this console's table at (tick / 60) mod 60; a kind-4 message with (tick, value) is sent when the last one was answered (so at most every other check); then, for the earlier of the two consoles' latest ticks, the two tables' entries are compared. **A difference sets `+0x0C`, and while racing the session ends at once** (`gamecomm_watch_stall`). The race report has a `DESYNC` field.

### Pauses, stalls, timeouts and the end

- **Pausing** online opens pause menu 6 ([ui.md](ui.md)): `gamecomm_send_pause(1)` (kind 0), the timers `+0x64` = 1,800 and `+0x68` = 3,600, a 61 s timeout; an unplugged pad also sends kind 2. Resuming sends kind 1; after a resume, during the race (not in the countdown's first 30 ticks, no finish clock running), 180 ticks of grace in which the world doesn't step and stalls aren't counted.
- **The limits** (`gamecomm_check_link`): **more than 5 pauses, or more than 2 unplug pauses, by either player ends the session** (reasons 2 and 3 for this console, `+0x28` for the other).
- **Stalls** (`gamecomm_watch_stall`, step 14): in the countdown or the race, each tick without the other's input counts; from the 10th the lag meter gains 1 a tick (and `+0xB4` counts the stall); at 60 the HUD shows "waiting for player" (`kT_OVRCMNWaitPlayer`) and `+0x84` is set; **30 s without a packet while racing, or the lag meter reaching 3,600, ends the session**. "The other player paused" is `kT_POPUPCMNOtherPauseMenu`.
- **Any timeout** `+0x94` running out, or the link lost, ends it too.
- **The end** (`gamecomm_end_session`): voice chat off, the HUD message cleared, `+0x04` set; when the UI is free, overlay 0x27 and game state 0xD (`gamecomm_show_end_overlay`). `gamecomm_record_end_reason` keeps a mask in `+0x20`: bit 0 `+0xA0`, 1 `+0xA4`, 2 this console quit, 3 the other quit, 4 the countdown begun, 5 racing, 6 finished, 7 the other's quit message, 8 quit before the race's end, 9 `+0x90`, 10 `+0xAC`; with the step it ended at.

### The race report (`0x25FA78`, `REPT`)

After an online race the lobby sends the server a report: the session (`WHEN`, `AUTH`, `COMMERR`, `SCOMERR`, `PINGRSLT`, `STALLCNT`, `CERRSTAT`, `CERRFLGS` (the mask above), `DIDQUIT0/1`, `FINISH0/1`, `DNF0/1`, `RSLTSLCK`, `RACETRA0`, `RACEEVE0`, `DESYNC`) and, per player, the stats the game keeps for each rider: name, quit, cheat, disconnected, character, race time, score, spin and flip degrees, grabs, rails, tricks landed, uber tricks, resets, wipeouts, `NUMFRAG`, `NUMDEAD`, `NUMPLAY`, `NUMCCHL`, `NUMPLAB`, `NUMSLAB`, air time, grab time, rail distance, the best air, grab and rail, top speed, top average speed, the speed sum and its ticks, six trick-level counts, the best trick points (`BESTRPO`), points, points lost to wipeouts and to resets. Which stats manager fields feed them isn't read.

## The debug menus

**None of them can be opened in the retail game.** The menus are global objects built by the debug area's static constructors (`dbgmenu_static_init`, `0x24E2A0`, and `dbgmenu_ai_static_init`, `0x250678`), but the two main menus that link them (`dbgmenu_vfx_main`, `0x24CCB8`, "Visual Effects Main Menu", and `dbgmenu_ai_vfx_main`, `0x2503A0`, "AIVisual Effects Main Menu") have no caller and no pointer, and nothing else pushes a menu in the game (`menusys_push`'s callers are the debug front end, [frontend.md](frontend.md), and the submenu item). The GameModule still makes a `MenuSys` (`+0xA4`) and asks it for input each tick. **So the values below are simply the game's settings: their defaults are what the game uses.** The WorldPainter overwrites the fog's, the screen tint's and the light glow's each tick unless "Override World Painter" is set ([effects.md](effects.md), `vfx_view_settings_apply`), so for those the defaults hold only until it does.

The menus are the debug menu framework's (below): an "Enable" is an integer item 0–1, other integers and floats have the range shown. "Read by" lists the functions that read the global directly (code-refs): "accessor" means the graphics manager's accessors (`0x395CF8`–`0x396C68`, which return the globals' addresses); "none found" means no direct reader in the executable (Xbox-only settings, or reached some other way). Defaults are the image's; colours are in `.bss` and set elsewhere.

What they change, in short (the readers are in [effects.md](effects.md), [render.md](render.md), [scripts.md](scripts.md)):
- **Visual Effects Test**: a HUD element tester (pick an element by id, move, scale and tint it, dump the HUD's data) and the WorldPainter's debug view of one layer (`0x2BB408`). All off.
- **Plants**: the plant models' sway, branch and rotation waves (`0x38E9C8`, `0x38EDF8`); "Enable" 1 of 0–2.
- **Light Glow**, **Depth Fog**, **Screen Tint** (with lightning flashes and gamma): the full-screen passes; their "Enable" is also tested by the modes' enter and leave (`femodule_enter`, `gamemodule_enter`, `gamemodule_may_leave`).
- **Detail System**: the snow's sparkles on the terrain patches (`bezier_man_flush`, `0x38D1E0`): count 8, world size 10, screen size 0–3, spin −0.0045.
- **Board Trail**: the board's track in the snow (`fx_trail_step`, `fx_trail_on_snow`, `fx_trail_reset`, `fx_trails_draw`), its depth by snow type: packed 5, loose 0, powder −20, deep powder −40.
- **PowerUpFXToggles**: the speed boost's streamers on; **hidden test switches** that force the trick-boost glow, the uber and super-uber sparks, and the boost, red and orange ribbons (`fx_trick_glow_step`, `fx_sparks_step`, `fx_boost_streamer_step`); the screen blur's seven values have no reader.
- **Snowfall Toggles**: "Enable Test Values" makes `snowfall_tick` use the test intensity, wind, flake size, wind rotation and flurries instead of the WorldPainter's; gravity × 1; additive snow (`snowfall_draw`).
- **Camera Splash**: the drops and ice crystals on the lens (`splash_tick`, `splash_spawn`, `splash_request_view`): up to 30 drops and 24 crystals; impacts within a distance of 450 and above an intensity of 105.
- **Flags**: the flag objects' update (`flag_tick`) and draw.
- **Tube**, **PathArrow**: the tube effect's size and grey (96, 96, 96); the path arrow's colour (blue) and "Enable" (off, tested by `slides_draw`); its shape and motion have no reader.
- **Avalanche**: the slides' simulation and drawing (`slides_update`, `slide_precompute`, `slide_slot_tick`, `slide_slot_draw`): update step 0.009, gravity 9, maximum speed 70, random bounces (chance 0.2), minimum impact speed 36; "Save" and "Load" (`slides_load_sav`) and "Trigger Avalanche" are debug actions.
- **Shadow**, **Snow Surface**, **Height Fog**, **Shell Renderer**: no reader at all on the PS2.

**Visual Effects Test Menu** (`0x248338`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Show All HUD Graphics | `gp+0x13A0` | 0 | 0–1 | accessor |
| Show Current Element | `gp+0x13A4` | 0 | 0–1 | accessor |
| Output HUD Data | `gp+0x13A8` | 0 | 0–1 | accessor |
| Current Element Id | `gp+0x13AC` | 0 | 0–1000 | accessor |
| Position X | `gp+0x13B0` | 0 | -640–640 | accessor |
| Position Y | `gp+0x13B4` | 0 | -480–480 | accessor |
| Size X | `gp+0x13B8` | 0 | -640–640 | accessor |
| Size Y | `gp+0x13BC` | 0 | -640–640 | accessor |
| Scale X | `gp+0x13C0` | 100 | -1–1000 | accessor |
| Scale Y | `gp+0x13C4` | 100 | -1–1000 | accessor |
| Alpha | `gp+0x13C8` | 0 | -255–255 | accessor |
| Red | `gp+0x13CC` | 0 | -255–255 | accessor |
| Green | `gp+0x13D0` | 0 | -255–255 | accessor |
| Blue | `gp+0x13D4` | 0 | -255–255 | accessor |
| Layer Offset | `gp+0x13D8` | 0 | -16–16 | accessor |
| World Painter Display Enable | `gp+0x13DC` | 0 | 0–1 | `0x2BB408`, accessor |
| World Painter LayerId | `gp+0x13E0` | 0 | 0–100 | `0x2BB408`, accessor |

**Plants Menu** (`0x248790`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x136C` | 1 | 0–2 | `0x2EF090`, accessor |
| Sway Amplitude | `gp+0x1370` | 0.035 | 0–2 | `0x38E9C8`, accessor |
| Sway Offset | `gp+0x1374` | 0 | -5–5 | `0x38E9C8`, accessor |
| Branch Amplitude | `gp+0x1378` | 0.1 | 0–2 | `0x38E9C8`, accessor |
| Rotation Amplitude | `gp+0x137C` | 0.12 | 0–2 | `0x38E9C8`, accessor |
| Position Scale | `gp+0x1380` | 50 | 0–1000 | `0x38EDF8`, accessor |
| Sway Frequency (x/600)Hz | `gp+0x1384` | 10 | 0–6000 | `0x38E9C8`, accessor |
| Rotation Frequency | `gp+0x1388` | 2.8 | 0–6000 | `0x38E9C8`, accessor |
| Branch Frequency (x/600)Hz | `gp+0x138C` | 12 | 0–6000 | `0x38E9C8`, accessor |
| Branch Frequency 2 (x/600)Hz | `gp+0x1390` | 5 | 0–6000 | `0x38E9C8`, accessor |
| Sway Direction | `gp+0x1394` | 0 | 0–360 | `0x38E9C8`, accessor |
| Branch Direction | `gp+0x1398` | 0 | 0–360 | `0x38E9C8`, accessor |

**Light Glow Menu** (`0x248B10`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x12F0` | 1 | 0–1 | `femodule_enter`, `gamemodule_enter`, `gamemodule_may_leave`, `0x232B70`, `0x36C2D0` |
| Override World Painter | `gp+0x12F4` | 0 | 0–1 | `vfx_view_settings_apply`, `0x36C2D0` |
| PS2 Capture Size (2^x) | `gp+0x12F8` | 8 | 4–8 | `0x36C2D0` |
| PS2 Minimum Intensity Cutoff | `gp+0x12FC` | 1 | 0–2 | `vfx_view_settings_apply`, `0x36C280` |
| PS2 Post-Cutoff Scale | `gp+0x1300` | 1 | 0–2 | `vfx_view_settings_apply`, `0x36C280`, `0x36C2D0` |
| PS2 Copy Intensity | `gp+0x1304` | 1 | 0–8 | `vfx_view_settings_apply`, `0x36C280` |
| PS2 Frame Source Intensity | `gp+0x1308` | 1 | 0–2 | `vfx_view_settings_apply`, `0x36C280` |
| PS2 Frame Blend Intensity | `gp+0x130C` | 1 | 0–2 | `vfx_view_settings_apply`, `0x36C280` |
| PS2 Blend Texture 0 | `gp+0x1310` | 0 | 0–2 | `0x36C2D0` |
| PS2 Blend Texture 1 | `gp+0x1314` | 0 | 0–2 | `0x36C2D0` |
| PS2 Blend Texture 2 | `gp+0x1318` | 0 | 0–2 | `vfx_view_settings_apply`, `0x36C280` |
| PS2 Blend Texture 3 | `gp+0x131C` | 0 | 0–2 | `vfx_view_settings_apply`, `0x36C280` |
| PS2 Texture Jitter | `gp+0x1320` | 2 | 0–8 | `0x36C2D0` |
| PS2 Show Textures | `gp+0x1324` | 0 | 0–1 | none found |
| Size | `gp+0x1328` | 1 | 0–64 | none found |
| Cutoff | `gp+0x132C` | 0 | 0–1 | none found |
| Colour Power | `gp+0x1330` | 1 | 0–4 | none found |
| Colour Scale | `gp+0x1334` | 0 | 0–64 | none found |
| Colour Ambient | `gp+0x1338` | 0 | 0–16 | none found |
| Size Power | `gp+0x133C` | 1 | 0–4 | none found |
| Size Scale | `gp+0x1340` | 0 | 0–64 | none found |
| Size Ambient | `gp+0x1344` | 0 | 0–64 | none found |
| Fade Rate | `gp+0x1348` | 0 | 0–1 | none found |
| Background Alpha | `gp+0x134C` | 255 | 0–255 | none found |
| Intensity Red | `gp+0x1350` | 0.299 | 0–1 | none found |
| Intensity Green | `gp+0x1354` | 0.587 | 0–1 | none found |
| Intensity Blue | `gp+0x1358` | 0.114 | 0–1 | none found |
| Intensity Alpha | `gp+0x135C` | 0 | 0–1 | none found |
| Intensity Scale | `gp+0x1360` | 0.3333 | 0–1 | none found |

**Depth Fog Menu** (`0x249268`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x124C` | 1 | 0–1 | `0x17FAD0`, `femodule_enter`, `0x22C820`, `gamemodule_enter`, `gamemodule_may_leave`, `0x232B70`, `0x233138`, `0x2337A0`, `0x36A6C8` |
| Override World Painter | `gp+0x1250` | 0 | 0–1 | `vfx_view_settings_apply`, `0x36A6C8` |
| Near Plane | `gp+0x1254` | 8500 | 1–100000 | `vfx_view_settings_apply`, `0x36A668` |
| Far Plane | `gp+0x1258` | 30000 | 1–100000 | `vfx_view_settings_apply`, `0x36A668` |
| Exponent | `gp+0x125C` | 1 | 0–2 | `vfx_view_settings_apply`, `0x36A668` |
| Density | `gp+0x1260` | 5 | 0–100 | `vfx_view_settings_apply`, `0x36A668` |
| XBox Skybox Density Scale | `gp+0x1264` | 0.8 | 0–1 | none found |
| Colour | `0x504120` | (.bss) | colour | — |

**Height Fog Menu** (`0x2494F0`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x12DC` | 0 | 0–1 | none found |
| Start Height | `gp+0x12E0` | -50000 | -100000–100000 | none found |
| Thickness | `gp+0x12E4` | 100 | 0.0001–10000 | none found |

**Detail System Menu** (`0x249630`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x1268` | 1 | 0–1 | accessor |
| Sparkle Spin Scale | `gp+0x126C` | -0.0045 | -1–1 | `bezier_man_flush`, accessor |
| PS2 Sparkle Count | `gp+0x1270` | 8 | 0–20 | `0x38D1E0`, accessor |
| PS2 Sparkle World Size | `gp+0x1274` | 10 | 0–500 | `bezier_man_flush`, accessor |
| PS2 Min Sparkle Screen Size | `gp+0x1278` | 0 | 0–100 | `bezier_man_flush`, accessor |
| PS2 Max Sparkle Screen Size | `gp+0x127C` | 3 | 0–100 | `bezier_man_flush`, accessor |
| XBox Sparkle Count | `gp+0x1280` | 8 | 1–300 | accessor |
| XBox - World Size | `gp+0x1284` | 10 | 0–500 | accessor |
| XBox - Min Screen Size | `gp+0x1288` | 0 | 0–100 | accessor |
| XBox - Max Screen Size | `gp+0x128C` | 3 | 0–100 | accessor |

**Shell Renderer Menu** (`0x249948`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x15E0` | 0 | 0–1 | none found |
| Model Texture Id | `gp+0x15E4` | 16 | 0–200 | none found |
| Shell Texture Id | `gp+0x15E8` | 7 | 0–200 | none found |
| Near Plane | `gp+0x15EC` | 10 | 1–10000 | none found |
| Far Plane | `gp+0x15F0` | 1000 | 1–10000 | none found |
| DistScale | `gp+0x15F4` | 10000 | 1–100000 | none found |
| Depth Scale | `gp+0x15F8` | 0.02 | 1e-05–2 | none found |
| Depth Brightness | `gp+0x15FC` | 0.9 | 0–1 | none found |
| Max Shells | `gp+0x1600` | 16 | 1–64 | none found |

**Screen Tint Menu** (`0x249BF0`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x1500` | 1 | 0–1 | `femodule_enter`, `gamemodule_enter`, `gamemodule_may_leave`, `0x232B70`, `0x38FFF0`, accessor |
| Override World Painter | `gp+0x1504` | 0 | 0–1 | `vfx_view_settings_apply`, `0x38FFF0`, accessor |
| Display Values | `gp+0x1508` | 1 | 0–1 | accessor |
| Tint Red | `gp+0x150C` | 1 | 0–2 | `vfx_view_settings_apply`, `0x38FFA8`, `0x3907B0`, accessor |
| Tint Green | `gp+0x1510` | 1 | 0–2 | `vfx_view_settings_apply`, `0x38FFA8`, `0x3907B0`, accessor |
| Tint Blue | `gp+0x1514` | 1 | 0–2 | `vfx_view_settings_apply`, `0x38FFA8`, `0x3907B0`, accessor |
| Fill Red | `gp+0x1518` | 0 | 0–1 | `vfx_view_settings_apply`, `0x38FFA8`, accessor |
| Fill Green | `gp+0x151C` | 0 | 0–1 | `vfx_view_settings_apply`, `0x38FFA8`, accessor |
| Fill Blue | `gp+0x1520` | 0 | 0–1 | `vfx_view_settings_apply`, `0x38FFA8`, accessor |
| XN Tint Red | `gp+0x1524` | 1 | 0–2 | accessor |
| XN Tint Green | `gp+0x1528` | 1 | 0–2 | accessor |
| XN Tint Blue | `gp+0x152C` | 1 | 0–2 | accessor |
| XN Lerp | `gp+0x1530` | 0 | 0–2 | accessor |
| Enable Lightning | `gp+0x1534` | 1 | 0–1 | `vfx_view_settings_apply`, `0x3907B0`, `0x390A18`, `0x390A48`, `0x390A70`, accessor |
| Frame Id | `gp+0x1538` | -1 | -1–1000 | `0x3907B0`, accessor |
| Lightning Chance | `gp+0x153C` | 0 | 0–1 | `vfx_view_settings_apply`, `0x3907B0`, accessor |
| Flash Fade In | `gp+0x1540` | 2 | 0–600 | `0x3907B0`, accessor |
| Flash Sustain | `gp+0x1544` | 2 | 0–600 | `0x3907B0`, accessor |
| Inverse Duration | `gp+0x1548` | 2 | 0–600 | `0x3907B0`, accessor |
| Recover Fade In | `gp+0x154C` | 7 | 0–600 | `0x3907B0`, accessor |
| Flash Scale | `gp+0x1550` | 0.4 | 0–2 | `0x3907B0`, accessor |
| Inverse Scale | `gp+0x1554` | 1 | 0–2 | `0x3907B0`, accessor |
| Recover Scale | `gp+0x1558` | 0.5 | 0–2 | `0x3907B0`, accessor |
| Flash Tint Red | `gp+0x155C` | 1.584 | 0–2 | `0x3907B0`, accessor |
| Flash Tint Green | `gp+0x1560` | 1.905 | 0–2 | `0x3907B0`, accessor |
| Flash Tint Blue | `gp+0x1564` | 1.998 | 0–2 | `0x3907B0`, accessor |
| Inverse Tint Red | `gp+0x1568` | 0.3333 | 0–2 | `0x3907B0`, accessor |
| Inverse Tint Green | `gp+0x156C` | 0.43 | 0–2 | `0x3907B0`, accessor |
| Inverse Tint Blue | `gp+0x1570` | 1.99 | 0–2 | `0x3907B0`, accessor |
| Recover Tint Red | `gp+0x1574` | 0.75 | 0–2 | `0x3907B0`, accessor |
| Recover Tint Green | `gp+0x1578` | 0.75 | 0–2 | `0x3907B0`, accessor |
| Recover Tint Blue | `gp+0x157C` | 2 | 0–2 | `0x3907B0`, accessor |
| Gamma Enable | `gp+0x1580` | 1 | 0–1 | accessor |
| Gamma Power | `gp+0x1584` | 1 | 0–2 | accessor |
| Gamma Tint Red | `gp+0x1588` | 1 | 0–2 | accessor |
| Gamma Tint Green | `gp+0x158C` | 1 | 0–2 | accessor |
| Gamma Tint Blue | `gp+0x1590` | 1 | 0–2 | accessor |
| Gamma Fill Red | `gp+0x1594` | 0 | 0–1 | accessor |
| Gamma Fill Green | `gp+0x1598` | 0 | 0–1 | accessor |
| Gamma Fill Blue | `gp+0x159C` | 0 | 0–1 | accessor |

**Shadow Menu** (`0x24A580`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x10D8` | 1 | 0–1 | none found |
| Show Shadow Polys | `gp+0x10DC` | 0 | 0–1 | none found |
| Shadow Dir X | `gp+0x10E0` | 0.7 | -1–1 | none found |
| Shadow Dir Y | `gp+0x10E4` | 0.3 | -1–1 | none found |
| Shadow Dir Z | `gp+0x10E8` | -0.4 | -1–1 | none found |
| Length | `gp+0x10EC` | 100000 | 0.1–100000 | none found |
| Intensity | `gp+0x10F0` | 0.5 | 0–1 | none found |
| Start UV | `gp+0x10F4` | 0.0042 | -64–64 | none found |
| End UV | `gp+0x10F8` | 1.808 | -64–64 | none found |

**Snow Surface Menu** (`0x24A858`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x1604` | 1 | 0–1 | none found |
| Enable Patch Reflect | `gp+0x1608` | 1 | 0–1 | none found |
| Base | `gp+0x160C` | 1 | 0–32 | none found |
| Bump | `gp+0x1610` | 5.3 | 0–32 | none found |
| Noise | `gp+0x1614` | 9 | 0–32 | none found |
| Min Colour Add | `gp+0x1618` | 0.48 | 0–3 | none found |
| Max Colour Scale | `gp+0x161C` | 0.83 | 0–3 | none found |

**Board Trail Menu** (`0x24AAB0`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x14A4` | 1 | 0–1 | none found |
| Inner Width Scale | `gp+0x14A8` | 5 | -100–100 | `fx_trail_step` |
| Outer Width Scale | `gp+0x14AC` | 2.9 | -1000–1000 | `fx_trail_step` |
| Height Scale | `gp+0x14B0` | 9 | -20–20 | `fx_trail_step` |
| Depth to Height Scale | `gp+0x14B4` | 0.2 | 0–1 | `fx_trail_step` |
| Packed Depth Scale | `gp+0x14B8` | 5 | -100–100 | `fx_trail_on_snow` |
| Loose Depth Scale | `gp+0x14BC` | 0 | -100–100 | `fx_trail_on_snow` |
| Powder Depth Scale | `gp+0x14C0` | -20 | -1000–1000 | `fx_trail_on_snow` |
| Deep Powder Depth Scale | `gp+0x14C4` | -40 | -1000–1000 | `fx_trail_on_snow` |
| Top Bias Front | `gp+0x14C8` | 0 | -1000–1000 | none found |
| Top Bias Behind | `gp+0x14CC` | 1000 | -1000–1000 | none found |
| Top Bias Clear | `gp+0x14D0` | 1000 | ±16,777,216 | none found |
| Inner Position Jitter | `gp+0x14D4` | 3 | -10–10 | `fx_trail_step` |
| Base U | `gp+0x14D8` | 0.375 | 0–1 | `fx_trail_reset` |
| Inner U | `gp+0x14DC` | 0.25 | 0–1 | `fx_trail_reset` |
| Outer U | `gp+0x14E0` | 0 | 0–1 | `fx_trail_reset` |
| Outer Normal Offset | `gp+0x14E4` | -0.5 | -10–10 | none found |
| Inner Normal Offset | `gp+0x14E8` | 0 | -10–10 | none found |
| Base Normal Offset | `gp+0x14EC` | 0.25 | -10–10 | none found |
| Num Fade Segments | `gp+0x14F0` | 16 | 0–64 | `fx_trails_draw` |
| Draw Fixup Layer | `gp+0x14F4` | 1 | 0–1 | `0x3869C8` |
| Use Slice Caps | `gp+0x14F8` | 0 | 0–1 | none found |

**Flags Menu** (`0x24B098`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| EnableUpdate | `gp+0x1168` | 1 | 0–1 | `flag_tick` |
| EnableRender | `gp+0x116C` | 1 | 0–1 | `0x34B478` |

**PowerUpFXToggles Menu** (`0x24B198`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable Speed Boost Streamers | `gp+0x1628` | 1 | 0–1 | `fx_boost_streamer_step` |
| Enable Speed Boost Screen Blur | `gp+0x162C` | 1 | 0–1 | none found |
| Max Screen Blur Percent | `gp+0x1630` | 0.6 | 0–1 | none found |
| Screen Blur Transition On Rate | `gp+0x1634` | 0.7 | 0–60 | none found |
| Screen Blur Transition Off Rate | `gp+0x1638` | 0.5 | 0–60 | none found |
| Screen Blur is not active at this speed | `gp+0x163C` | 75 | 0–120 | none found |
| Screen Blur is full at this speed | `gp+0x1640` | 100 | 0–120 | none found |
| Speed Boost Time before Blur | `gp+0x1644` | 1 | 0–100 | none found |
| Test Trick Boost | `gp+0x1648` | 0 | 0–1 | `fx_trick_glow_step`, `fx_air_streamer_draw` |
| Enable SpeedBoostFX | `gp+0x164C` | 1 | 0–1 | `fx_boost_streamer_draw` |
| Uber State Test | `gp+0x1650` | 0 | 0–1 | `fx_sparks_step` |
| Super Uber State Test | `gp+0x1654` | 0 | 0–1 | `fx_sparks_step` |
| Test Speed Boost Ribbon | `gp+0x1658` | 0 | 0–1 | `fx_boost_streamer_step` |
| Test Red Ribbon | `gp+0x165C` | 0 | 0–1 | `fx_boost_streamer_step` |
| Test Orange Ribbon | `gp+0x1660` | 0 | 0–1 | `fx_boost_streamer_step` |

**Snowfall Toggles** (`0x24B5B0`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable Test Values | `gp+0x1664` | 0 | 0–1 | `snowfall_tick` |
| Test Snowfall Intensity | `gp+0x1668` | 0 | 0–4 | `snowfall_tick` |
| Test Snowfall Wind | `gp+0x166C` | 0 | 0–100 | `snowfall_tick` |
| Test Snowflake Size | `gp+0x1670` | 6 | 0.1–10 | `snowfall_tick` |
| Test Wind Rotation | `gp+0x1674` | 0 | 0–360 | `snowfall_tick` |
| Test Snow Flurries | `gp+0x1678` | 1 | 0–1 | `snowfall_tick` |
| Snow Gravity Multiplier | `gp+0x167C` | 1 | -2–5 | `snowfall_tick` |
| Snow Fluff Intensity | `gp+0x1680` | 0 | 0–1 | `snowfall_tick` |
| Snow Fluff Wind Intensity | `gp+0x1684` | 0 | 0–100 | `snowfall_tick` |
| Snow Flake Colour | `0x5053B8` | (.bss) | colour | — |
| Snow Fluff Colour | `0x5053C8` | (.bss) | colour | — |
| Test Additive Snowfall | `gp+0x1688` | 0 | 0–1 | `snowfall_draw` |

**Camera Splash Menu** (`0x24B928`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x1174` | 1 | 0–1 | `splash_tick`, `0x2F3B50` |
| Render | `gp+0x1178` | 1 | 0–1 | `0x2F3B50` |
| Max Drops | `gp+0x117C` | 30 | 1–30 | `0x2F34D0` |
| Max Crystals | `gp+0x1180` | 24 | 1–30 | `0x2F3368`, `splash_tick` |
| Percentage Ice Crystals | `gp+0x1184` | 0.6 | 0–1 | `splash_spawn` |
| Percentage Ice Crystal Spawn | `gp+0x1188` | 0.01 | 0–1 | `splash_tick` |
| Ice Crystal Minimum in Group | `gp+0x118C` | 1 | 1–10 | `splash_spawn` |
| Ice Crystal Maximum in Group | `gp+0x1190` | 3 | 1–10 | `splash_spawn` |
| Max Spawn Per Crystal | `gp+0x1194` | 2 | 1–10 | `splash_tick` |
| Farthest Impact Distance | `gp+0x1198` | 450 | 0–2000 | `splash_request_view` |
| Lowest Impact Intensity | `gp+0x119C` | 105 | 0–120 | `splash_request_view` |
| Lowest Snowfall For Impacts | `gp+0x11A0` | 1 | 0–10 | `splash_request_view` |
| Impact Multiplier | `gp+0x11A4` | 1.1 | 0–10 | `splash_request_view` |
| Lowest Snowfall Amount | `gp+0x11A8` | 1.5 | 0–10 | `0x2F4058` |
| Snowfall Multiplier | `gp+0x11AC` | 0.015 | 0–10 | `0x2F4058` |
| Min Velocity For Pushoff | `gp+0x11B0` | 50 | 0–10 | `0x2F2538`, `0x2F2D58` |
| Drop Min Life Span | `gp+0x11B4` | 6 | 0–100 | `0x2F22C0` |
| Drop Max Life Span | `gp+0x11B8` | 9 | 0–100 | `0x2F22C0` |
| Drop Min Size | `gp+0x11BC` | 4 | 0–40 | `0x2F22C0`, `splash_tick` |
| Drop Max Size | `gp+0x11C0` | 6 | 0–40 | `splash_spawn` |
| Drop Max Width Height Difference | `gp+0x11C4` | 10 | 0–10 | `0x2F22C0` |
| Drop Min Velocity Jiggle X | `gp+0x11C8` | -0.03 | -10–10 | `0x2F2538` |
| Drop Max Velocity Jiggle X | `gp+0x11CC` | 0.03 | -10–10 | `0x2F2538` |
| Drop Min Velocity Jiggle Y | `gp+0x11D0` | -0.01 | -10–10 | `0x2F2538` |
| Drop Max Velocity Jiggle Y | `gp+0x11D4` | 0.04 | -10–10 | `0x2F2538` |
| Drop Min Size Growth | `gp+0x11D8` | -0.03 | -10–10 | `0x2F2538` |
| Drop Max Size Growth | `gp+0x11DC` | 0.07 | -10–10 | `0x2F2538` |
| Drop Min Push Off Speed | `gp+0x11E0` | 0.02 | 0–10 | `0x2F2538` |
| Drop Max Push Off Speed | `gp+0x11E4` | 0.07 | 0–10 | `0x2F2538` |
| Drop Maximum Velocity | `gp+0x11E8` | 6 | 0–100 | `0x2F2538` |
| Drop Min Velocity Usage | `gp+0x11EC` | 0 | 0–10 | `0x2F2538` |
| Drop Max Velocity Usage | `gp+0x11F0` | 1 | 0–10 | `0x2F2538` |
| Crystal Max Rotation Overall Change | `gp+0x11F4` | 360 | 0–720 | `0x2F22C0` |
| Drop Tint Min | `0x5040E0` | (.bss) | colour | — |
| Drop Tint Max | `0x5040F0` | (.bss) | colour | — |
| Crystal Group Spacing X | `gp+0x11F8` | 18 | 0–100 | `0x2F3368` |
| Crystal Group Spacing Y | `gp+0x11FC` | 14 | 0–100 | `0x2F3368` |
| Crystal Min Life Span | `gp+0x1200` | 8 | 0–100 | `0x2F2A98` |
| Crystal Max Life Span | `gp+0x1204` | 12 | 0–100 | `0x2F2A98` |
| Crystal Min Size | `gp+0x1208` | 6 | 0–40 | `0x2F2A98` |
| Crystal Max Size | `gp+0x120C` | 10 | 0–40 | `0x2F2A98` |
| Crystal Max Width Height Difference | `gp+0x1210` | 15 | 0–10 | `0x2F2A98` |
| Crystal Min Velocity Jiggle X | `gp+0x1214` | -0.01 | -10–10 | `0x2F2D58` |
| Crystal Max Velocity Jiggle X | `gp+0x1218` | 0.01 | -10–10 | `0x2F2D58` |
| Crystal Min Velocity Jiggle Y | `gp+0x121C` | 0 | -10–10 | `0x2F2D58` |
| Crystal Max Velocity Jiggle Y | `gp+0x1220` | 0.025 | -10–10 | `0x2F2D58` |
| Crsytal Min Time In One Jiggle Direction | `gp+0x1224` | 1.5 | 0–10 | `0x2F2D58` |
| Crsytal Max Time In One Jiggle Direction | `gp+0x1228` | 4 | 0–10 | `0x2F2D58` |
| Crystal Min Size Growth | `gp+0x122C` | -0.05 | -10–10 | `0x2F2D58` |
| Crystal Max Size Growth | `gp+0x1230` | 0.1 | -10–10 | `0x2F2D58` |
| Crystal Min Push Off Speed | `gp+0x1234` | 0.02 | 0–10 | `0x2F2D58` |
| Crystal Max Push Off Speed | `gp+0x1238` | 0.02 | 0–10 | `0x2F2D58` |
| Crystal Maximum Velocity | `gp+0x123C` | 5 | 0–100 | `0x2F2D58` |
| Crystal Max Rotation Overall Change | `gp+0x1240` | 360 | 0–720 | `0x2F2A98` |
| Crystal Tint Min | `0x504100` | (.bss) | colour | — |
| Crystal Tint Max | `0x504110` | (.bss) | colour | — |

**Tube Menu** (`0x24C668`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x10FC` | 1 | 0–1 | `0x372208`, accessor |
| Scale Width | `gp+0x1100` | 2.5 | 0–1000 | `0x372208`, accessor |
| Scale Height | `gp+0x1104` | 5 | 0–1000 | `0x372208`, accessor |
| R | `gp+0x1108` | 96 | 0–255 | `0x372060`, `0x3720F0`, accessor |
| G | `gp+0x110C` | 96 | 0–255 | `0x372060`, `0x3720F0`, accessor |
| B | `gp+0x1110` | 96 | 0–255 | `0x372060`, `0x3720F0`, accessor |

**PathArrow Menu** (`0x24C878`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x1114` | 0 | 0–1 | `slides_draw` |
| Forward Width | `gp+0x1118` | 20 | 0–1000 | none found |
| Middle Width | `gp+0x111C` | 10 | 0–1000 | none found |
| Rear Width | `gp+0x1120` | 10 | 0–1000 | none found |
| Forward Length | `gp+0x1124` | 20 | 0–1000 | none found |
| Rear Length | `gp+0x1128` | 30 | 0–1000 | none found |
| Height | `gp+0x112C` | 30 | 0–1000 | none found |
| R | `gp+0x1130` | 0 | 0–255 | `0x3725E0` |
| G | `gp+0x1134` | 0 | 0–255 | `0x3725E0` |
| B | `gp+0x1138` | 255 | 0–255 | `0x3725E0` |
| A | `gp+0x113C` | 255 | 0–255 | `0x3725E0` |
| Move Speed | `gp+0x1140` | 20 | 0–1000 | none found |
| Draw Speed | `gp+0x1144` | 1 | 0–1000 | none found |
| Distance | `gp+0x1148` | 200 | 50–1000 | none found |
| Path Id | `gp+0x114C` | 2 | 0–1000 | none found |
| Max Tick | `gp+0x1150` | 90 | 1–18000 | none found |

**Avalanche Menu** (`0x24FBB0`)

| Setting | Global | Default | Range | Read by |
|---|---|---|---|---|
| Enable | `gp+0x958` | 1 | 0–1 | `slides_update`, `slides_draw`, `0x2F7960` |
| Recalc | `gp+0x95C` | 0 | -1–1 | `slides_update`, `0x2F7960` |
| Brightness | `gp+0x960` | 1.3 | 0–4 | `0x2D52E8`, `0x2F7960` |
| Use Light Map Colour | `gp+0x964` | 1 | 0–1 | `0x2F7960` |
| Use End Colour | `gp+0x968` | 0 | 0–1 | `0x2F7960` |
| Square Lerp Value | `gp+0x96C` | 1 | 0–1 | `0x2F7960` |
| Save | `gp+0x970` | 0 | 0–1 | `0x2D80E0`, `0x2F7960` |
| Load | `gp+0x974` | 0 | 0–1 | `slides_load_sav`, `0x2F7960` |
| Min Impact Velocity | `gp+0x978` | 36 | 0–120 | `slide_precompute`, `0x2F7960` |
| Render Emitters | `gp+0x97C` | 1 | 0–1 | `slide_slot_draw`, `0x2F7960` |
| Render N Lines | `gp+0x980` | 0 | 0–63 | `0x2D8728`, `slide_slot_draw`, `0x2F7960` |
| Trigger Avalanche | `gp+0x984` | 0 | -1–1 | `slides_update`, `0x2F7960` |
| Update | `gp+0x988` | 1 | -1–1 | `slides_update`, `0x2F7960` |
| Update Time Step | `gp+0x98C` | 0.009 | 0–1 | `slide_piece_at`, `slide_slot_tick`, `0x2F7960` |
| Rotational Velocity Scale | `gp+0x990` | 7 | 0–1000 | `slide_precompute`, `0x2F7960` |
| Random Bounce Chance | `gp+0x994` | 0.2 | 0–1 | `slide_precompute`, `0x2F7960` |
| Random Bounce Velocity Scale XY | `gp+0x998` | 15 | 0–1000 | `slide_precompute`, `0x2F7960` |
| Random Bounce Velocity Scale Z | `gp+0x99C` | 85 | 0–1000 | `slide_precompute`, `0x2F7960` |
| Random Bounce Velocity Scale | `gp+0x9A0` | 1 | 1–1000 | `slide_precompute`, `0x2F7960` |
| Avalanche Id | `gp+0x9A4` | 0 | 0–1000 | `slides_update`, `0x2F7960` |
| Gravity | `gp+0x9A8` | 9 | 0–127 | `slide_precompute`, `0x2F7960` |
| Velocity Damping | `gp+0x9AC` | 0 | 0–1 | `slide_precompute`, `0x2F7960` |
| Normal Velocity Scale | `gp+0x9B0` | 0.3 | 0–1 | `slide_precompute`, `0x2F7960` |
| Forward Velocity Scale | `gp+0x9B4` | 1 | 0–1 | `slide_precompute`, `0x2F7960` |
| Normal To Forward Scale | `gp+0x9B8` | 1 | 0–1 | `slide_precompute`, `0x2F7960` |
| Max Velocity | `gp+0x9BC` | 70 | 1–119 | `0x2D6200`, `0x2F7960` |
| Damping | `gp+0x9C0` | 0.05 | 0–1 | `0x2F7960` |
| Num Particles | `gp+0x9C4` | 1 | 1–1024 | `0x2F7960` |
| Default Size | `gp+0x9C8` | 180 | 1–1000 | `0x2F7960` |
| Patch Colour Scale | `gp+0x9CC` | 1 | 0–10 | `slide_precompute`, `0x2F7960` |
| Patch Colour Scale 2 | `gp+0x9D0` | 1 | 0–10 | `slide_piece_at`, `0x2F7960` |
| Seed | `gp+0x9D4` | 2 | -1–1000 | `0x2F7960` |

**Not reachable even through the main menu**: "Render Toggles" (`0x247828`, in the saves area, built at `0x4C92E0`) is the main menu's first entry; the Shell Renderer menu (`dbgmenu_shell`) is never built. The VisualEffectsMan's seventeen toggle objects ([effects.md](effects.md)) carry these menus' names.

### The framework (`tools`)

**`MenuSys`** (`0x2CBD40`, the GameModule's `+0xA4`): a stack of menus (`+0x00` the depth, then the menus), open while not empty. **`menusys_input`** (`0x2CBDE8`) reads a command from input action 0x3D of the polled input map (`input_value`), or, with none, from a USB keyboard (Return select, Escape back, the arrows, Insert and Delete; printable keys kept at `+0x50`): 0 up, 1 down, 2 left, 3 right, 6 select, 7 back, 9 and 10 (Insert, Delete); then the top menu's input (its vtable at `+0x12C`, `+0x14`), whose result 1 pops the menu and 2 closes them all. `menusys_push` and `menusys_pop` call the menus' push and pop hooks.

**A menu** (`dbgmenu_new`, `0x2CA780`, vtable `0x486840`) holds items added by `dbgmenu_add_item` (`0x2CB9F0`); it draws a framed panel (`0x2CB1C0`) and the items, each sized from its texts (`0x2CA1F0`). **Items** share a base (`dbgitem_base_new`, `0x2C9F80`: `+0x08` an id, `+0x10` the vtable, `+0x14` the name, `+0x18` the value's pointer); their vtables (`0x4862D8`–`0x486898`, 0x50 bytes apart) have `+0x14` input, `+0x24` measure, `+0x2C` draw:

| Kind | Constructor | Vtable | Arguments |
|---|---|---|---|
| title | `dbgitem_label_new` `0x2CCFC8` | `0x486610` | text |
| gap | `dbgitem_separator_new` `0x2CD078` | `0x4865C0` | pixels (40 in every menu) |
| integer | `dbgitem_int_new` `0x2CD620` | `0x486520` | pointer, minimum, maximum, name |
| float | `dbgitem_float_new` `0x2CDA10` | `0x4864D0` | minimum, maximum (float registers), id, pointer, name |
| link | `dbgitem_submenu_new` `0x2CC9F0` | `0x486750` | menu, name |
| text | `dbgitem_text_new` `0x2CCB18` | `0x486700` | name |
| action | `dbgitem_action_new` `0x2CCCC0` | `0x4866B0` | id, name, function |
| callback on select | `0x2CCE50`, `0x2CCE90` | `0x486660` | (`[Callback on Select]`) |
| choice | `0x2CC4D8`–`0x2CC560` | `0x4867A0` | (`-- Invalid --` out of range) |
| text field | `dbgitem_string_new` `0x2CE140` | `0x486430` | name, 15 characters |
| colour | `dbgitem_colour_new` `0x2CFFD8` | `0x486278` | name, pointer: a submenu of four channels (`dbgitem_channel_new`, `0x4863E0`) and a swatch |
| others | `0x2CC228`, `0x2CD120`–`0x2CD1C8`, `0x2CDE98` | `0x4867F0`, `0x486570`, `0x486480` | not read |

A float item changes with the analogue axis, faster the longer it is held and slower with two shoulder modifiers (÷5, ÷20, both ÷50), clamped to its range (`dbgitem_float_input`). The online debug menus of the front end ([frontend-online.md](frontend-online.md)) use the same kit.

## Tools: the Huffman codex

`0x2C8070`–`0x2C9E28` is EA's Huffman "codex" (its description, `huff_about`: `HUFF`, "Huffman", by FrANK G. Barchard). Packed data starts with a 2-byte header: 0x30FB plain, 0x32FB delta-coded, 0x34FB double delta-coded, with 0x100 added when an unpacked size follows the 3-byte packed size (`huff_is`, `huff_size`). **The encoder (`huff_encode`, `0x2C9E28`) packs saved replays** (the replay writer `0x2710A8`, `0x271238`, [loading.md](loading.md)); the decoder it pairs with (`huff_decode`, `0x2C82C8` → `0x2C73E8`, in the worldpainter area) is used by the snapshot streams ([system.md](system.md)). Nothing in the riding game uses it. Read in full and ported 2026-10-11 (`ssx3_formats::huff`, [formats/huff.md](../formats/huff.md)): `0x2C8498` (the lengths: the two lightest weights paired, searched from the list's end), `0x2C8420` (a leaf's depth), `0x2C87A0` (a number), `0x2C89D0`/`0x2C8958` (a symbol; the clue as the clue, 0 and nine bits), `0x2C8A20` (the numbers' class table).

## The rest

- **A block heap** (`0x251098`–`0x252D58`, debug area): EA's named heaps with sentinels and a memory dump; `0x252968` (128-byte aligned) is used by `rider_setup` and the sound. Separate from the system allocator ([system.md](system.md)).
- **The video texture** (`VIDTEX`, `0x253E40`–`0x255298`): the movie player's frame target ([loading.md](loading.md)).
- **The USB keyboard** (`usbkb_poll`): up to eight keyboards, each a ring of 64 two-byte keys; the front end's input and the debug menu read it.
- **DNAS** (`dnas_authenticate`) and the network set-up program (`NTGUI_EU.ELF`), **voice chat** (`cVoipMan`), **the shared EA login** (`cSharedLoginMan`), **EA Messenger** (`BuddyMan`): skimmed; none of them changes the game outside an online session except the account file on the memory card.
- **Build strings**: the lobby product `SSX-ER-PS2-2004`, version `Beta 1.04EU`, `Sep 17 2003`; the game comm's build tag `EU_R_F004`; language codes from the language option (`en`/`GB`, `fr`/`FR`, `de`/`DE`, `es`/`ES`).

## Corrections to other docs

- [main.md](main.md), *The tick test*: `0x266610` is the USB keyboard's poll (`usbkb_poll`, when `cUsbKeyboard` at gp+0x318 exists), not the replay's step.
- [gameflow.md](gameflow.md): the input sync's lead is (⌊(latency + hold/60) × 60⌋ + 2) × hold samples and its second argument is the hold (2 or 3 ticks), not a lead from the session alone; `0x237290` is its per-tick exchange, `0x237828` the ready test and `0x2378A0` the take (above).
- [system.md](system.md), *Random numbers*: online, `+0xD4` holds the host's own state on the host (`rand_save` there) and the host's state received in the handshake on the client; both then `rand_restore` it, so both consoles' game generators match.
- [README.md](README.md), areas: `0x251098`–`0x255298` (the block heap, the movie player and the video texture) are not debug menus or network code; the tools area holds the debug menu framework, not callbacks.

## Open questions

- The lobby's `SEED` (`LobbyMan+0xB0`) has no reader found; the race's randomness comes from the host's state instead.
- What sets the flag at gp+0xDF8 (end reason 1), and `+0x90`, `+0xA0`, `+0xA4`, `+0xAC` of the game comm (bits of the end mask).
- `0x534534` (no AI riders in the lobby's game): its setter isn't read.
- The pause timers `+0x64`/`+0x68` are counted down here; what the online pause menu does when they run out is in the overlays ([ui.md](ui.md)).
- The setup manager's message kinds 1–13 (handlers in the paths-input area) are only skimmed.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x248338` | `dbgmenu_vfx_test` | read | Visual Effects Test Menu: the HUD element tester and the WorldPainter layer view (table above). |
| `0x248790` | `dbgmenu_plants` | read | Plants Menu (table above). |
| `0x248B10` | `dbgmenu_light_glow` | read | Light Glow Menu. |
| `0x249268` | `dbgmenu_depth_fog` | read | Depth Fog Menu (and a colour). |
| `0x2494F0` | `dbgmenu_height_fog` | read | Height Fog Menu. |
| `0x249630` | `dbgmenu_detail` | read | Detail System Menu (the snow sparkles). |
| `0x249948` | `dbgmenu_shell` | read | Shell Renderer Menu; never built (no caller, not in the main menu). |
| `0x249BF0` | `dbgmenu_screen_tint` | read | Screen Tint Menu, lightning and gamma. |
| `0x24A580` | `dbgmenu_shadow` | read | Shadow Menu: nothing reads its values. |
| `0x24A858` | `dbgmenu_snow_surface` | read | Snow Surface Menu: nothing reads its values. |
| `0x24AAB0` | `dbgmenu_board_trail` | read | Board Trail Menu. |
| `0x24B098` | `dbgmenu_flags` | read | Flags Menu (the flag objects' update and draw). |
| `0x24B198` | `dbgmenu_powerup_fx` | read | PowerUpFXToggles Menu. |
| `0x24B5B0` | `dbgmenu_snowfall` | read | Snowfall Toggles. |
| `0x24B928` | `dbgmenu_camera_splash` | read | Camera Splash Menu (drops and ice crystals on the lens). |
| `0x24C668` | `dbgmenu_tube` | read | Tube Menu. |
| `0x24C878` | `dbgmenu_path_arrow` | read | PathArrow Menu. |
| `0x24CCB8` | `dbgmenu_vfx_main` | read | Visual Effects Main Menu: links to the seventeen menus. Never called. |
| `0x24D058`–`0x24D098` (3) | — | skim | Menu vtable thunks: on push / on pop forward to the base (`0x2CBC88`, `0x2CBCF8`); a `this` return. |
| `0x24D0D8`–`0x24E190` (10) | — | skim | The ten static menus' destructors (Render Toggles, Visual Effects Test, Light Glow, Depth Fog, Screen Tint, Board Trail, PowerUp, Snowfall, Camera Splash, Path Arrow: each destroys its items, then `0x2CA7A8`). |
| `0x24E2A0` | `dbgmenu_static_init` | read | The unit's static constructor and destructor (`0x24FB70`, `0x24FB90` call it with 1 and 0): builds the seventeen menus as globals (`0x4C92E0` Render Toggles, `0x4C9D28`, `0x4CA1C0`, `0x4CA8F8`, `0x4CACC8`, `0x4CB5E8`, `0x4CB7E8`, `0x4CBB50`, `0x4CC4B0`, `0x4CC7E0`, `0x4CCAA8`, `0x4CD078`, `0x4CD240`, `0x4CD688`, `0x4CE6A8`, `0x4D0BF0`, `0x4D0E80`) and registers their destructors. |
| `0x24F088`–`0x24FB90` (47) | — | skim | Per-menu vtable thunks (push, pop) and the other menus' destructors; `0x24FB70`, `0x24FB90` the static init's callers. |
| `0x24FBB0` | `dbgmenu_avalanche` | read | Avalanche Menu (the slides' tuning). |
| `0x2503A0` | `dbgmenu_ai_vfx_main` | read | AIVisual Effects Main Menu: one link, Avalanche Effects (`0x4D1688`). Never called. |
| `0x250428`–`0x250468` (3) | — | skim | Its vtable thunks. |
| `0x2504A8` | — | skim | The Avalanche menu's destructor. |
| `0x250678` | `dbgmenu_ai_static_init` | skim | The unit's static constructor: builds the Avalanche menu at `0x4D1688`. |
| `0x250FB8`–`0x251078` (5) | — | skim | Thunks, a destructor, the static init's two callers. |
| `0x251098`–`0x252D58` (34) | — | skim | A block heap (EA's, not the system allocator of [system.md](system.md)): up to 64 heaps by id (`0x4D1E38`, cleared by `0x2510B8`); `bheap_create` (`0x2510E0`) lays a heap out with `%s LOW` and `%s HIGH` sentinel blocks (tag `SB`), free blocks `FB` and used `OB` in address-ordered lists; `bheap_alloc` (`0x2523D8`, flags: 0x100 from the top, 0x200 best fit, alignment) and its wrappers `0x252928`–`0x252A98` (`0x252968`: 128-byte aligned, used by `rider_setup` and the sound); free, resize, statistics; `bheap_dump` (`0x2519D8`, the `Type Name Address Size Actual Type CRC Sentinel` listing, `TOTAL FREE MEMORY`). `0x251D70` (34 callers) only frees through `mem_free_array`. |
| `0x252D90`–`0x253578` (13) | — | skim | The movie player (`MoviePlayer`, `movie_player_open` `0x252E70`, `movie_player_begin` `0x253090`, `movie_player_tick` `0x253410`): [loading.md](loading.md), *Movies*. |
| `0x2535A8`–`0x253E28` (6) | — | skim | A unit's static constructor (`0x253630`, 2,008 bytes, via `0x253E08`: constant vectors copied into globals) and thunks. |
| `0x253E40`–`0x253EE8` (4) | — | skim | The video texture (`VIDTEX`): `0x253E40` new (from `movie_player_begin`), two vtable methods, `0x253EE8` its set-up (the texture and its pages). |
| `0x254290`–`0x255298` (12) | — | skim | The video texture's rest: `vidtex_destroy` (`0x254290`), the frame upload (`0x2543A8`), vtable `0x47FBF0` methods, a second copy of the static constructor (`0x254938` via `0x255298`). |
| `0x2552B8`–`0x255318` (4) | — | skim | The channel base class: constructor, destructor (vtable `0x480C9C`), reset, close. |
| `0x255338` | `comm_create` | read | `cCommSystem` (0x34 bytes) at gp−0x250. |
| `0x255370` | `comm_shutdown` | read | Destroys it, clears gp−0x250. |
| `0x255398` | `comm_init` | read | The comm system (above): its lock, the 256-block pool, state 1; `NetConnStartup` (`0x3F3700`). |
| `0x255488` | `comm_destroy` | read | The lock and the pool freed. |
| `0x2554E8` | — | read | Returns the build tag `EU_R_F004`. |
| `0x2554F8` | `comm_tick` | read | The connection's state machine (above); in state 5 updates the channel. Runs from `game_tick_due`. |
| `0x2556D0` | `comm_open_channel` | read | A `cDSockChannel` in the one slot: listen (host) or connect to `address:port`. |
| `0x2557A0` | `comm_close_channel` | read | Closes and destroys the slot's channel. |
| `0x255810`–`0x255918` (6) | `comm_channel_*` | read | The slot's channel: exists, connected (`+0x24`), latency (`+0x2C`), receive (`+0x3C`), send (`+0x44`), lost (the comm's error, else the channel's `+0x04`). |
| `0x255940`–`0x255998` (2) | — | read | The pool: take a 0xFC-byte block, give it back (under the lock). |
| `0x2559F8` | — | skim | Reads the network configurations (`0x3F37B0`, up to 10 at `0x536190`) into gp−0x24C. |
| `0x255A28` | `comm_connect` | read | Connects with configuration n: state 2, a 9,000-tick timeout. |
| `0x255A78` | `comm_disconnect` | read | `NetConnDisconnect` if connected; state 1. |
| `0x255AC0` | `comm_fail` | read | Disconnects; state 6 with a reason (`time` for a timeout). |
| `0x255B10` | — | read | The console's address (`NetConnStatus('addr')`), if it has one. |
| `0x255B60` | — | skim | Runs the network set-up program `cdrom0:\NTGUI_EU.ELF;1`. |
| `0x255B88` | `dnas_authenticate` | skim | DNAS (Sony's network authentication): a `DNASMAN` object (0xA50 bytes) loads its overlay (`OVERLAY.DAT` from `data/config/slesovf.big`), waits for state 3, authenticates the title (`SLES_51697`, `AuthData`, `CONFIG.DAT`), waits for state 5, frees it. |
| `0x255C60`–`0x2560B8` (12) | — | skim | The `DNASMAN` object: the overlay archive, constructor and destructor, overlay load (`ElfData`), the authentication's start, step (a switch, table `0x47FD80`) and end. |
| `0x256170` | `dsockchan_new` | read | `cDSockChannel` (0x20 bytes, vtable `0x480C40`): latency `+0x10` starts at 0.1 s. |
| `0x2561C0` | — | skim | Its destructor. |
| `0x256208` | `dsockchan_receive` | read | Reads link frames (4-byte header: byte 2 must be 5, byte 3 the length; empty frames are keep-alives) until one fits. |
| `0x2562B8` | — | skim | Its send: the payload with the same header. |
| `0x256338` | `dsockchan_connect` | read | Opens a DirtySock link to `%s:%d:%d` (address, port, port); state 1. |
| `0x2563D0` | — | skim | The same, listening (the host). |
| `0x256470` | — | skim | Close. |
| `0x2564D8` | `dsockchan_update` | read | State 1: `0x256530` (connecting), state 2: `0x256580` (connected: the latency kept up to date). |
| `0x256530`–`0x256580` (2) | — | skim | The connecting and connected steps. |
| `0x256680` | — | read | Latency: the float at `+0x10`. |
| `0x256688`–`0x2566B0` (2) | — | skim | Allocation for the network library (tag `RpcAlloc`) and its free. |
| `0x2566D0` | `gamecomm_create` | read | `cGameComm` (0x5F0 bytes, tag `cGameComm`) at gp−0x21C. |
| `0x256728` | `gamecomm_shutdown` | read | Destroys it, clears gp−0x21C. |
| `0x256750` | `gamecomm_init` | read | Its fields (channel, host flag), the step 0, rings cleared, the ping socket (`0x3E6F28`). |
| `0x2569B8` | `gamecomm_destroy` | read | Frees the set-up buffer, every queued packet and the ping socket. |
| `0x256B10` | `gamecomm_set_step` | read | Sets the handshake's step; odd steps re-arm the 30 s timeout; step 14 agrees the latency, 60 s; step 15 clears the stall flags. |
| `0x256BB0` | `gamecomm_tick` | read | The ping's replies, the lag meter, then every tick's work and the handshake (above). |
| `0x2570E8` | `gamecomm_local_quit` | read | This console quits: `+0x10`, the quit time. |
| `0x257150` | `gamecomm_record_end_reason` | read | Once: the end mask `+0x20` and the step `+0x1C` (above). |
| `0x257228` | `gamecomm_pause_timers_tick` | read | Counts down the pause timers `+0x64` (30 s, not while both are paused) and `+0x68` (60 s). |
| `0x2572A0` | `gamecomm_check_link` | read | Ends the session on a lost link, too many pauses or unplugs (either side), a full lag meter or the timeout. |
| `0x2573D0` | `gamecomm_end_session` | read | Ends the session: voice off, the HUD message cleared, the end overlay armed. |
| `0x2574A0` | `gamecomm_show_end_overlay` | read | When the UI is free: overlay 0x27, game state 0xD. |
| `0x257558` | `gamecomm_watch_stall` | read | Step 14's watch: ticks without input, the stall flag at 60, the 30 s timeout. |
| `0x2576B0` | `gamecomm_receive` | read | The next packet of a channel, its payload copied out; channel 0 resets the stall counters. |
| `0x2577B0` | `gamecomm_pump_incoming` | read | Reads every waiting packet into its channel's ring (32 deep). |
| `0x257898` | `gamecomm_flush_outgoing` | read | Sends the queued packets while the link takes them. |
| `0x257970` | `gamecomm_send` | read | A packet (channel, payload): sent at once if nothing is queued, else queued (32). |
| `0x257A70` | `gamecomm_read_control` | read | Channel 3's messages (above). |
| `0x257C38` | `gamecomm_receive_text` | read | A channel-1 message. |
| `0x257C60`–`0x257C90` (2) | — | skim | A packet: allocate (0xF0 bytes, tag `tGameCommPacket`), free. |
| `0x257CB0` | `gamecomm_block_received` | read | No block being received. |
| `0x257CC0` | `gamecomm_receive_block` | read | Receive n bytes into a buffer (channel 2). |
| `0x257CD0` | `gamecomm_pump_block_in` | read | Receives the block in chunks of up to 236 bytes. |
| `0x257D58` | `gamecomm_block_sent` | read | No block being sent. |
| `0x257D68` | `gamecomm_send_block` | read | Send n bytes from a buffer. |
| `0x257D78` | `gamecomm_pump_block_out` | read | Sends it in chunks of up to 236 bytes. |
| `0x257E08` | `gamecomm_agree_latency` | read | `+0x11C` = the larger of the two latencies, at least one tick. |
| `0x257E38` | `gamecomm_latency` | read | The channel's latency + `+0x120` ticks. |
| `0x257E80` | `gamecomm_ping_server` | read | Sends `SSXPingServer` datagrams to an address (four tries, every four ticks) and waits n seconds for an echo; always passes without broadband. |
| `0x257F20` | `gamecomm_sync_at_load` | read | The race load's sync (above). |
| `0x258188` | `gamecomm_wait_ready` | read | The start barrier: ready messages, waits for the other's. |
| `0x258268` | `gamecomm_send_pause` | read | This console pauses (control 0, counted) or resumes (control 1). |
| `0x258348` | `gamecomm_arm_timeout` | read | Sets the timeout `+0x94` (forced, or only when nobody is paused or the race is under way). |
| `0x258380` | `gamecomm_resume_grace` | read | After a resume, during the race's early ticks: 180 ticks of grace `+0x3FC`. |
| `0x258428` | `gamecomm_local_finished` | read | `+0x48` = 1; stall flags cleared (from `race_retire_players`). |
| `0x258440` | `gamecomm_countdown_begun` | read | `+0x7C` = 1 (from `gamestate_countdown_enter`). |
| `0x258460` | `gamecomm_race_begun` | read | `+0x80` = 1, the start time; buddy presence "playing" (from the race state's enter). |
| `0x258520` | `gamecomm_race_ended` | read | `+0x80` = 0, step 15, the end times. |
| `0x2585B8` | `gamecomm_leave_race` | read | From `race_leave`: buddy presence, the quit message, the race ended; the client restores its own character slot. |
| `0x2586A0` | `gamecomm_send_quit` | read | Control 5. |
| `0x2586D8` | `gamecomm_send_unplug_pause` | read | Control 2, counted (from `ov_open_pause` when a pad is unplugged). |
| `0x258728` | `gamecomm_send_text` | read | A string on channel 1 (the in-race quick messages, `0x210E38`). |
| `0x258788` | `gamecomm_hud_message` | read | The HUD's message: the other paused (`kT_POPUPCMNOtherPauseMenu`) or waiting (`kT_OVRCMNWaitPlayer`), or none. |
| `0x2589F8` | `gamecomm_check_sync` | read | The checksum exchange and comparison (above). |
| `0x258B70` | `lobby_start_game` | read | The lobby's game: the Network interface gets the opponent and the session; `net_peer_connect`. |
| `0x258C70` | `net_lang_code` | read | The option's language (bits 22–24 of `0x535010`) as `en`, `fr`, `de`, `es`. |
| `0x258DA8` | `net_country_code` | read | The same as `GB`, `FR`, `DE`, `ES`. |
| `0x258EE0`–`0x258EF8` (2) | — | read | The front end module's online objects: the connection watcher (`+0xB5AB0`), the peer connection (`+0xB5ABC`). |
| `0x258F10`–`0x258F38` (2) | — | read | Allocation tagged `Lobby`; its free. |
| `0x258F58` | — | read | Passes a `NetEvent` to the top front-end state (its message method). |
| `0x258FB0`–`0x259190` (7) | — | skim | Lobby helpers: text copies and the event list's small methods. |
| `0x2591F8` | `lobby_init` | read | `LobbyMan` (0x300 bytes) at gp−0xB0: the server `ps2ssx04.ea.com`, the `NetEvent` list `+0xF0`, two lists. |
| `0x259350` | — | skim | Connects to the lobby server (from `0x25B3B0`). |
| `0x2595D0`–`0x259788` (4) | — | skim | Lobby message handlers (table `0x4A294C`, `0x4A298C`): each posts a `NetEvent`. |
| `0x259838` | — | skim | Incoming messages: `challenge`, `badversion`, `ignore`, `abortChal`, broadcasts. |
| `0x259EF8` | `lobby_on_game_start` | read | The game's start from the server (above): the race set-up, `lobby_start_game`, event 0xEF. |
| `0x25A378`–`0x25A808` (9) | — | skim | The product and version sent at login (`SSX-ER-PS2-2004`, `PROD`, `VERS` `Beta 1.04EU` `Sep 17 2003`, `LANG`, `SLUS`/`SLES_51697`), text messages (`TEXT`). |
| `0x25A868` | — | skim | A chat message (`ChatEvent`). |
| `0x25A978` | — | skim | The lobby's tick (from `femodule_tick`): the library's update, its replies turned into `NetEvent`s. |
| `0x25B330` | — | read | Sends a lobby command (`0x3E86F8`), its transaction at `+0x40`, a timeout at `+0xE0`. |
| `0x25B378` | `lobby_create` | read | Allocates `LobbyMan`. |
| `0x25B3B0`–`0x25B400` (2) | — | skim | Lobby start-up (connect) and shut-down. |
| `0x25B528` | `lobby_disconnect` | read | Ends the session; state 0. |
| `0x25B570`–`0x25E070` (38) | — | skim | Account and persona transactions, each a command and a reply handler posting a `NetEvent`: rooms and users (`ROOMS=1 USERS=1 RANKS=0 MESGS=1 GAMES=1`), create an account (`NAME PASS SPAM MAIL PMAIL GEND BORN DEFPER ALTS MINAGE`), options, change account (`CHNG`), the password by e-mail, personas (`PERSONAS`, `PERS`, `CPAT`, `CDEV`), stats (`STAT`), login, ping, the buddy server's address (`BUDDYSERVERNAME`, `BUDDYPORT`, `BUDDYRESOURCE`, `BUDDYMSGTIMEOUT`). |
| `0x25E148`–`0x25F1E8` (21) | — | skim | Rooms, users and rankings (`INDEX CHAN START RANGE SEQN`, `PERS STAT RANK ADDR ROOM`), game kinds (`KIND`, `DeathRace`, `QMFP`), the lists' helpers. |
| `0x25F350`–`0x25F998` (12) | — | skim | Challenges: `chal`/`play` modes, host, private messages (`PRIV TEXT ATTR`), `decline`, `abortChal`, `lockChal`. |
| `0x25FA78` | — | skim | The race report (`REPT`) to the server (above). |
| `0x260990`–`0x260C38` (3) | — | skim | Errors: a `NetEvent` for a failure, the error names (`Duplicate`, `Timeout`, `Unknown Error Code %08x`), the lobby's reset. |
| `0x260CA8` | `buddy_create` | read | `BuddyMan` (0xF0 bytes) at gp+0x250; a 86,400 (one day) field. |
| `0x260D30`–`0x261258` (11) | — | skim | Buddy server connection: shut-down, login (`0x260F70`, `/cso/`), `0x2610F0` connect if not, `0x261188` online, `0x261130` disconnect, the news date (`2003-10-20`). |
| `0x2612F0`–`0x262380` (23) | — | skim | Buddy lists and private messages (`TYPE USER SUBJ BODY TIME`, `cPrivateMessage`), their events. |
| `0x2623B8`–`0x262E50` (13) | — | skim | Presence (`SSXID`, `LOCID`, "is playing SSX 3": `0x262490`), challengers (`cChallenger`, `0x262818`), adding and removing buddies (`0x262D40`, `0x262E50`). |
| `0x262F08`–`0x2633D0` (14) | — | skim | Buddy list accessors for the front end's messenger screens. |
| `0x263418` | — | skim | Posts a `NetErrorEvent` with a reason. |
| `0x263550` | `net_watch_online_tick` | read | Waits for the comm system: online gives event 0x105, an error or a timeout a `NetErrorEvent`. |
| `0x2636C0`–`0x2636D8` (2) | — | skim | Small methods (vtable `0x480A2C`). |
| `0x263708` | `net_peer_connect` | read | Sets the race up for two humans, marks the session networked (`0x534530` = 1, port 3658, host flag `0x534538`), opens the channel to the peer, starts voice chat when enabled. |
| `0x2638D0` | — | skim | The peer connection failed: shut down, an event. |
| `0x263A18` | `net_peer_tick` | read | Connecting, then the set-up manager, then `cGameComm` and the race's load (above). |
| `0x263D58` | `setupman_create` | read | `cSetupMan` (300 bytes) at gp+0x2F4. |
| `0x263DC0`–`0x263E60` (3) | — | skim | Its shut-down, constructor, start. |
| `0x263FE0` | `setupman_update` | read | The pre-race exchange's messages (above). |
| `0x264688`–`0x264B78` (10) | — | skim | Its messages: allocate (`tGameCommPacket`), receive (`0x2646D8`), send (`0x264910`), pumps, the start (`0x2649E0`), character messages (`0x264A18`, `0x264B78`). |
| `0x264CB0` | `setupman_send_character` | read | Sends this console's character (host: state 1 → 2). |
| `0x264D40`–`0x265490` (10) | — | skim | The host's handlers (`0x264EB8`, `0x264FB8`, `0x2650C0`) and the update lists (`cSetupMan_Update`). |
| `0x2655A8`–`0x2662A0` (42) | — | skim | `cSharedLoginMan` (8 bytes, gp+0x2F8): lets EA's login library use the shared EA account file on the memory card through a table of 17 callbacks (`0x442618`: `%s/%s` paths, state gp+0x2FC). |
| `0x266450`–`0x266488` (2) | — | skim | Allocation for EA's library (`TibExtMemAlloc`) and its free. |
| `0x2664B0`–`0x2665D0` (5) | — | skim | `cUsbKeyboard` (0x464 bytes, gp+0x318): create, init (`libusbkb`), destroy. |
| `0x266610` | `usbkb_poll` | read | Polls up to eight USB keyboards: each one's keys into a 64-entry ring (two bytes a key), its lock LEDs. Runs from `game_tick_due`. |
| `0x2668D0` | — | skim | The next key of a keyboard (for the front end's input and the debug menu). |
| `0x2669C8`–`0x266DF0` (15) | — | skim | `cVoipMan` (8 bytes, gp+0x31C): voice chat (`LGAUD.IRX`, `VOIPF.IRX`): create, destroy, connect to the peer (`0x266A80`), off (`0x266B20`), on (`0x266B58`), mute. |
| `0x266E50`–`0x266FF0` (2) | — | skim | Voice for a private message and for a challenger. |
| `0x267190` | — | skim | The unit's static constructor (from `0x269BC8`). |
| `0x267AD0`–`0x267B38` (9) | — | skim | The channels' default methods (connected: state 2; alive: 1). |
| `0x267B40`–`0x267FD0` (15) | — | skim | The `NetEvent` subclasses' constructors and destructors (vtables `0x480B4C`–`0x480C2C`), `ChatEvent`'s. |
| `0x2C8070` | `huff_about` | read | The codex's description (`CODEXABOUT`: `HUFF`, "Huffman", FrANK G. Barchard). |
| `0x2C8190` | — | read | Reads an n-byte big-endian number. |
| `0x2C81C8` | `huff_is` | read | 100 if the header is a Huffman one (0x30FB–0x35FB), else 0. |
| `0x2C8278` | `huff_size` | read | The unpacked size: three bytes after the header (after five when bit 0x100 is set). |
| `0x2C82C8` | `huff_decode` | read | Decodes through `0x2C73E8` (the worldpainter area); the snapshot streams use it. |
| `0x2C82E8` | — | skim | Delta-codes a buffer (each byte less the one before). |
| `0x2C8328` | `huff_put_bits` | read, ported | Writes n bits, most significant first through a 24-bit window (over 16: the high part, then 16); a partial last byte is never written (`ssx3_formats::huff`). |
| `0x2C8420`–`0x2C8A20` (7) | — | skim | The tree: counts, sorting, code lengths, the table's set-up. |
| `0x2C8B70` | `huff_build_codes` | read, ported | The counts, the clue, the runs' escapes, the lengths (held to 15) and the canonical codes; with the replay's options 0x39 and 15 ([formats/huff.md](../formats/huff.md)). |
| `0x2C9770` | `huff_write` | read, ported | The clue, the counts by length, the symbols as skips, the data (runs escaped by the clue), the end. |
| `0x2C9C88` | `huff_encode_core` | read | The header (0x30FB plain, 0x32FB delta, 0x34FB double delta; +0x100 when the unpacked size differs, then that size), the table, the data; returns the packed size. |
| `0x2C9E28` | `huff_encode` | read | Encodes a buffer (context 0x31EC bytes, `HuffEncodeContext`), delta-coding it once or twice first by the option; used to pack saved replays (`0x2710A8`, `0x271238`). |
| `0x2C9F80` | `dbgitem_base_new` | read | An item: `+0x04` 1, `+0x08` an id, `+0x10` the vtable (`0x486898`). |
| `0x2C9FA8` | `dbgitem_destroy` | read | The base destructor (618 callers: the menus' destructors). |
| `0x2C9FD8`–`0x2CA1D0` (14) | — | skim | The item's defaults and the input queries on the menu system's command (up, down, left, right, select, back; an analogue left and right; two shoulder modifiers). |
| `0x2CA1F0` | — | read | An item's box from up to three texts: padding 16 or 32, at least 100 wide, a line + 12 high. |
| `0x2CA490`–`0x2CA6B0` (2) | — | skim | Text drawing for items. |
| `0x2CA780` | `dbgmenu_new` | read | The menu base (vtable `0x486840`, at the menu's `+0x12C`). |
| `0x2CA7A8`–`0x2CB7F0` (15) | — | skim | The menu's methods: destroy, layout, draw (`0x2CAA80`), the framed panel (`0x2CB1C0` with `0x2CB078`), selection and scrolling. |
| `0x2CB9F0` | `dbgmenu_add_item` | read | Adds an item (461 callers). |
| `0x2CBA78`–`0x2CBCF8` (8) | — | skim | Menu helpers; `0x2CBC88` on push, `0x2CBCF8` on pop. |
| `0x2CBD40`–`0x2CBDE0` (5) | — | skim | `MenuSys`: create (the GameModule's `+0xA4`), destroy, `0x2CBDC0` open, `0x2CBDE0` set open. |
| `0x2CBDE8` | `menusys_input` | read | The command (above) from input action 0x3D, or from a USB keyboard; the top menu's input; 1 pops, 2 closes all. |
| `0x2CBF70`–`0x2CC078` (10) | — | skim | MenuSys accessors. |
| `0x2CC0E0` | `menusys_push` | read | Pushes a menu (the old top's pop hook, the new one's push hook), opens. |
| `0x2CC188` | `menusys_pop` | read | Pops; closes when empty. |
| `0x2CC228`–`0x2CC480` (4) | — | skim | An item kind (vtable `0x4867F0`): constructor and methods. |
| `0x2CC4D8`–`0x2CC960` (6) | — | skim | A choice item (vtable `0x4867A0`, `-- Invalid --` for a value out of its list): constructors and methods. |
| `0x2CC9F0` | `dbgitem_submenu_new` | read | A link to a menu (vtable `0x486750`). |
| `0x2CCA48`–`0x2CCAF0` (3) | — | skim | Its methods: select pushes the menu. |
| `0x2CCB18` | `dbgitem_text_new` | read | A text line (vtable `0x486700`). |
| `0x2CCB60`–`0x2CCC08` (3) | — | skim | Its methods. |
| `0x2CCC30`–`0x2CCC78` (2) | — | skim | Action item constructors (vtable `0x4866B0`). |
| `0x2CCCC0` | `dbgitem_action_new` | read | An action: name, an id, a function. |
| `0x2CCD30`–`0x2CCE10` (3) | — | skim | Its methods. |
| `0x2CCE50`–`0x2CCE90` (2) | — | skim | Callback-on-select item constructors (vtable `0x486660`). |
| `0x2CCEF8`–`0x2CCFA0` (3) | — | skim | Its methods (`[Callback on Select]`). |
| `0x2CCFC8` | `dbgitem_label_new` | read | A title (vtable `0x486610`). |
| `0x2CD010`–`0x2CD050` (3) | — | skim | Its methods. |
| `0x2CD078` | `dbgitem_separator_new` | read | A gap of n pixels (vtable `0x4865C0`). |
| `0x2CD0C0`–`0x2CD118` (3) | — | skim | Its methods. |
| `0x2CD120`–`0x2CD1C8` (3) | — | skim | A second integer kind's constructors (vtable `0x486570`). |
| `0x2CD2A0`–`0x2CD518` (4) | — | skim | Its methods. |
| `0x2CD578`–`0x2CD5D0` (2) | — | skim | Integer item constructor variants. |
| `0x2CD620` | `dbgitem_int_new` | read | An integer (vtable `0x486520`): name, pointer, minimum, maximum. |
| `0x2CD6E0`–`0x2CD950` (4) | — | skim | Its methods (`-99999999` for the width). |
| `0x2CD9B0` | — | skim | A float constructor variant. |
| `0x2CDA10` | `dbgitem_float_new` | read | A float (vtable `0x4864D0`): name, pointer, minimum, maximum, scale 1. |
| `0x2CDAA0` | `dbgitem_float_input` | read | Changes it by the analogue axis, faster the longer it is held, slower with the shoulder modifiers (÷5, ÷20, both ÷50), clamped. |
| `0x2CDCA0`–`0x2CDE28` (4) | — | skim | Its methods (formats `%.4f`…`%.0f` by the range). |
| `0x2CDE98` | — | skim | A second float kind (vtable `0x486480`, `%3.2f`). |
| `0x2CDF18`–`0x2CE0C8` (3) | — | skim | Its methods. |
| `0x2CE140` | `dbgitem_string_new` | read | A text field of 15 characters (vtable `0x486430`). |
| `0x2CE1B0`–`0x2CE638` (3) | — | skim | Its methods (editing). |
| `0x2CEA48` | `dbgitem_channel_new` | read | One channel of a colour (vtable `0x4863E0`). |
| `0x2CEAA0`–`0x2CEEF0` (3) | — | skim | Its methods (`%.3f  %03d`). |
| `0x2CF4B0`–`0x2CFD30` (20) | — | skim | The colour's submenu (vtables `0x486328`/`0x486388`; also used by the slides area, `0x2D00F8`) and its swatch (vtable `0x4862D8`). |
| `0x2CFFD8` | `dbgitem_colour_new` | read | A colour: a submenu of four channels and a swatch. |
