# Paths and input, second pass: the online events, the playback files, the replay's streams

The functions in `0x268030`–`0x270000` that the first passes left skimmed (round of 2026-10-12): 128, every one read as PLAN.md §4 asks (disassembled, or decompiled where long; constants and strings resolved; callers and vtable slots from `code-calls`/`code-refs`). Little here is the AI paths or the pad: the area holds the tail of the online code, the paths unit's static constructor, the development mission recorder (`PlaybackMan`, [system.md](system.md)) and the replay's and snapshot's plumbing ([replays.md](replays.md)). Of all of it only the replay channel's cap and the snapshot restore act in an offline race.

## The online events (`0x268030`–`0x269BC8`)

`NetEvent`s are 8-byte records (`+0x00` the code, `+0x04` the vtable) and larger subclasses, posted on the lobby's list (`LobbyMan`, gp−0xB0, `+0xF0`: a circular list of 12-byte "StlBlock" nodes {next, prev, the event}, new ones at the tail) for the front end's states ([network.md](network.md)). The strings are the library's reference-counted strings: `0x318000` builds one from a C string (empty: the shared `0x48D644`), `0x317F88` releases one (count at −0xC).

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x268030`, `0x268118`, `0x2681E8`, `0x268308`, `0x2683B0`, `0x268448`, `0x2684E8` | — | read | The subclasses' copy methods (vtable slot `+0x10`): each allocates its record ("NetEvent") and copies it: code 0x102 with tag `lock` and two strings (vtable `0x480B40`); 0x102 `down` and one string (`0x480B20`); 0xE3, two strings, four words and 12 bytes (`0x480B00`); 0xE5, a string and a word (`0x480AE0`); 0xFB, two words (`0x480AC0`); 0xFC, three words (`0x480AA0`); 0x10D (0x164 bytes: three 32-byte names copied with `strcpy`, `0x4162E4`, and 20 bytes from `+0x148`; `0x480A80`). |
| `0x2680C0`, `0x268188`, `0x2682B0`, `0x268380`, `0x268418`, `0x2684B8` | — | read | Their deleting destructors: the strings released, the base vtable `0x480C20` put back, freed on bit 0. |
| `0x2685B8` | — | read | From `lobby_init` (twice): a record of nine strings set empty. |
| `0x268608` | — | read | No reference: a destructor (vtable `0x46D500` at `+0x0C`) releasing three strings. |
| `0x268678` | — | read | A deleting destructor (vtable `0x480A50` at `+0x3C`) releasing two strings. |
| `0x2686E0` | — | read | From `0x260D30` (the lobby's teardown): an object's destructor releasing the string `+0xEC` and freeing two arrays (`+0xAC`–`+0xB4`, `+0xBC`–`+0xC4`; one element freed with `mem_free`, more with `mem_free_array`); after it, two getters of `+0x00`. |
| `0x2687B8`–`0x268D08` (34) | — | read | Pointer-to-member trampolines whose addresses the lobby's commands hand to the library as reply callbacks: each adds the delta of its member-pointer record (`0x4A2948`…`0x4A2D38`) to its third argument (the `LobbyMan`) and calls one handler: `0x25D3E8`, `0x2596D8`, `0x259788`, `0x2595D0`, `0x259838`, `0x2595F0`, `lobby_on_game_start`, `0x25B570`, `0x25BA58`, `0x25BDE8`, `0x25C000`, `0x25C218`, `0x25C5D0` (two in `0x268970`), `0x25CBD8`, `0x25CD70`, `0x25D000`, `0x25D260`, `0x25D620`, `0x25D8A8`, `0x25DB08`, `0x25DCC0`, `0x25DE60`, `0x25E2B8`, `0x25E518`, `0x25E828`, `0x25ED58`, `0x25F5C8`, `0x25F948`, `0x260990`, `0x2612F0`, `0x261750`, `0x261498`, `0x261698`, `0x2615E8`, `0x261748` (the handlers: [network.md](network.md)). |
| `0x268D30`, `0x268DF0`, `0x268EB0`, `0x268F68`, `0x269028`, `0x2690E8` | — | read | `setupman_update`'s message handlers, each called once: the set-up manager's state word (`+0x00`) set from the message, the player's character taken (the local one by `0x264A18`, `0x268D30` and `0x268DF0`; the remote one by `0x264AA8`, `0x268F68` and `0x269028`), and an 8-byte `NetEvent` posted: 0xF3, 0xF4, 0xF7 (state only), 0xF3, 0xF5, 0xF7. |
| `0x2691A0`, `0x2694F8`, `0x2695B8` | — | read | Post a `cSetupMan_Update` event 0xFB (vtable `0x480AC0`; `+0x08` 1 for the local side, 0 for `0x2695B8`; `+0x0C` the argument). |
| `0x269260`, `0x269670`, `0x269740` | — | read | Post 0xFC (`0x480AA0`; `+0x08` 1, 1, 0; `+0x0C`, `+0x10` the two arguments). |
| `0x269330` | — | read | The state moved on: below 6 kept; 6–7 to 8; 9 to 10; else kept. Then message 0xB with the state sent (`0x264B78`) and 0xFD posted (vtable `0x480D50`, `+0x08` 1). |
| `0x269420` | — | read | State 8 goes back to 7; message 0xC sent; 0xFE posted (`+0x08` 1). |
| `0x269808`, `0x2698B8`, `0x269968`, `0x269A18` | — | read | The state set from the message; 0xFD (`+0x08` 1, 0) or 0xFE (vtable `0x480D30`; 1, 0) posted. |
| `0x269AC8`, `0x269B48` | — | read | 0xFD's and 0xFE's destructors (through the base's, `0x267B40`). |
| `0x269AE8`, `0x269B68` | — | read | Their copy methods: a 12-byte record with the code, the vtable and `+0x08`. |
| `0x269BC8` | — | read | `.ctors` (`0x43CA78`): the unit's static constructor `0x267190(1, 0xFFFF)`. |

## The paths unit's tail

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x26B810` | — | read | The paths unit's static initialiser `(1, 0xFFFF)`: the colour table every camera unit also carries (at `0x4D29C8`…, read nowhere else) and gp+0x20E8 (written only here). After its return, unreferenced helpers: a vector copied from `+0x0C` with w 1; getters of `+0x04` and `+0x00`. |
| `0x26C138` | — | read | An empty function. |
| `0x26C140` | — | read | The third path class's (vtable `0x480E30`) empty method; then getters of `+0x38`, `+0x3C` and the float `+0x38`. |
| `0x26C160` | — | read | `.ctors` (`0x43CA7C`): `0x26B810(1, 0xFFFF)`. |

## The mission recorder (`PlaybackMan`)

Development only: its files, `data\missions\<name>_<id>.pb`, are not on the disc ([system.md](system.md)). Fields: `+0x04` the current frame (0x1C22C bytes, header `0xDBAC0101`, room 0x1C200), `+0x08` its name, `+0x10` its mode, `+0x14` a memory stream (vtable `0x481208`) over `+0x4C`, "SaveFrameData" (0x14000 bytes), `+0x50` the missions, `+0x54` the slots' count, `+0x58` the slots ("tPlaybackFile", 12 bytes: the mission id, its data, its length), `+0x70` busy, `+0x74` the slot loading, `+0x78` the open file's handle.

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x26C2B0` | `playbackman_delete` | read | From `gamemodule_leave`: its pad object (`+0x00`, `0x316610` with 3) deleted, `+0x6C` and `+0x68` freed, `playbackman_release`, the stream's vtable put back, freed on bit 0. |
| `0x26C320` | `playback_poll_load` | read | While a file is open (`+0x78` ≥ 0) and its read has finished (`0x3DF4D0` = 1): its data and size (`0x3DF528`); with both, a "PlaybackFile" buffer of that size made the loading slot's data, its length set, the bytes copied and the loader's buffer freed (`0x251D70`); the handle −1. |
| `0x26C410` | `playbackman_init` | read | The name copied to `+0x08`; mode 0; `+0x74`, `+0x78` −1; "SaveFrameData" and the stream over it (`0x26D350`, `memstream_attach`); "CurrentFrame" zeroed with its header; the slots made (each id −1, no data); the event's challenges (back-end interface 10: `event_challenge_count`, `event_challenge_id`) as the slots' mission ids, their count `+0x50`. |
| `0x26C5C0` | `playbackman_release` | read | The open file closed (`0x3DF640`), every slot's data freed, the slots, "SaveFrameData" and the current frame freed; `+0x10`, `+0x70` 0. |
| `0x26C6C0` | `playback_mission_ready` | read | 0 for a mission without a slot; 1 when its data is in, or when no file is loading; 0 while one is. |
| `0x26C718` | `playback_mission_open` | read | 0 without a slot, 1 with its data in; else the slot made the loading one and `"|data\missions\<name>_<id>.pb"` (gp+0x33C, `0x4A2DC8`, gp+0x338) opened (`0x3DF1E0`, 0x100): 1 and the handle kept, or 0. |
| `0x26C7B8` | `playback_reset` | read | Playback stopped (`0x26CB20`), `+0x70` and the mode 0, the current frame cleared to its header. |
| `0x26C820` | `playback_mission_prepare` | read | Unless busy: the mission's slot opened, then polled (`playback_poll_load`, with `0x3E5510(0)` and `0x3E4E98(1)` between, a frame's wait) until ready; its data decoded into the current frame; 1 when that has frames (`+0x0C` > 0). |
| `0x26CD10` | `playback_mission_slot` | read | A mission id's slot index, else −1. |
| `0x26CD48` | `playback_mission_decode` | read | A slot without data: the current frame cleared to its header, 0; else `huff_decode` of its data into the frame, 1. |

## The replay's channels, frames and streams

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x26CDC8` | `replay_channel_new` | read | A channel: "CmdFrame", 0x8000 bytes (4,096 8-byte entries) at `+0x0C`, then emptied. |
| `0x26CE10`, `0x26CE58` | — | read | Its deleting destructor; its buffer freed. |
| `0x26CE90` | — | read | Emptied: `+0x00` (the count), `+0x04`, `+0x08` 0. |
| `0x26CF50` | `replay_channel_new_run` | read | A new run: with 4,096 entries already, nothing stored: the replay (`[[gp−0x848]+0x84]+0x28`) is **held** (`+0x610` = 1, the countdown `+0x614` = 180); else the 8-byte word stored with its low 12 bits replaced by 1 (a run of one tick) and the count raised. |
| `0x26D310` | — | read | A frame's constructor: the stream base, vtable `0x4811C0`, `0x26D350`. |
| `0x26D350` | — | read | A frame cleared: `+0x08`, `+0x0C`, `+0x10`, `+0x30` 0; `+0x1C` four zero bytes; `+0x20`–`+0x2C`, `+0x34` −1. |
| `0x26D4F8` | — | read | A frame saved: four bytes from the argument to `+0x1C`, `snapshot_save` into it, `+0x30` = the replay's `+0x3C8`. |
| `0x26D6B0` | `snapshot_save_group` | read | A world-object group (the manager at gp+0x2918): the count written (8 bytes, through the stream's `+0x08`), then each object's own save (its slot `+0x60`). |
| `0x26D7B0` | `snapshot_save_dead_nodes` | read | Group 8: the count, then each object's world instance id (`[+0x18]+0x78`, 4 bytes). |
| `0x26D8F8` | — | read | A thunk to `snapshot_restore` (from `0x26C940` and `replay_frame_restore`). |
| `0x26D918` | `snapshot_restore` | read | What `snapshot_save` wrote, read back in order: group 1 rejoined, groups 1 and 8 emptied, the world's instance flags reset (`world_reset_instance_flags`), the stream rewound; the `rand` state (24 bytes, `rand_restore`), gp+0x2B08 and gp+0x2B0C (4 bytes each); `wp_queries_restart`; `be_load`; the GameModule's load (its slot `+0x48`); the riders' manager's `+0xCC` object's (slot `+0x40`); the slides (`slides_restore_state`); the scripts (`0x30BA48`, gp+0xD00); `crowd_load`, `crowd3d_load`, `multiparticles_load`; group 1's objects (`snapshot_load_group`); the dead nodes (`snapshot_load_dead_nodes`); `0x103578` on the riders' manager's `+0xA4`; group 1's after-load pass (`objects_after_load`); `0x12B788` (the riders' manager); `0x22E830` (the cameras' list). |
| `0x26DAE8` | `snapshot_load_group` | read | The count (8 bytes), that many `world_object_load`, then the group rejoined (`objects_join_group`). |
| `0x26DB80` | `objects_after_load` | read | Each object of the group: its slot `+0x18`. |
| `0x26E068` | `snapshot_load_dead_nodes` | read | The count, then per id (4 bytes, −1 by default) a "Dead Object" (0x1C bytes) made by `deadnode_new` on the world instance it names (the world's block table `[[gp+0x16E0]]+0x08` by its low byte, that block's `+0x1C` table by the rest; 0 when missing). |
| `0x26E2D0`, `0x26E330`, `0x26E398` | — | read | Intrusive doubly linked lists ({head, tail, count}; a node's next `+0x14`, previous `+0x18`): set up, unlink a node (count less one), take the head. |
| `0x26E608` | `memstream_init` | read | The memory stream (vtable `0x481208`): `+0x04` the buffer, `+0x08` the write end, `+0x0C` the read cursor, `+0x10` the bytes used, all 0. |
| `0x26E630`, `0x26E678`, `0x26E690` | — | read | Its buffer: allocated ("Frame Block"), attached (start, size: cursors at the start, the end at start + size, the size used), freed. |
| `0x26E6D8`, `0x26E6E8` | — | read | Rewinds: the read cursor to the start; the write end to the start and the count 0. |
| `0x26E6F8`, `0x26E748` | — | read | Slots `+0x08` and `+0x10` of `0x4811C0` and `0x481208`: write (copy at the end, both counts advanced), read (copy from the cursor, advanced). |
| `0x26E790` | — | read | From `world_object_load`: peeks a 16-bit value (reads a word, puts the cursor back). |
| `0x26E7E0` | `replay_frame_unpack` | read | Two words from the source (the packed length the second), `huff_decode` into the frame's buffer, the source advanced by the packed length, the write end at the start + the decoded size, the read cursor rewound; 1. |
| `0x26E870`, `0x26E930` | — | read | Slots `+0x18`, `+0x20`: read an object by id (4 bytes; −1 none; the GameModule's instance manager `instman_by_id`, else the world's block table) and read a world instance (8 bytes: the id and 16 flag bits; its `+0x0C` set to the argument, its `+0x08` keeping bits `0xFFFF0300` and taking the rest from the stream). |
| `0x26EA00`, `0x26EA50` | — | read | Slots `+0x28`, `+0x30`: write an object's id (`+0x78`, −1 for none; 4 bytes), write an instance reference (`[+0x18]`'s id and its 16 bits at `+0x08`; 8 bytes). |
| `0x26EAB0`, `0x26EAB8` | — | read | Empty: hooks `replay_frame_load`, `replay_take_frame`, `replay_frame_restore` and `replay_save_frames` call. |
| `0x26F150` | — | read | From `replay_destroy`: each of the replay's frames (`+0x08` of them, 0x38 bytes from `+0x2C`) has its buffer freed; the lists `+0x3B0`, `+0x3BC` emptied. |
| `0x26F1C0` | — | read | Empty (from `replay_destroy` and `replay_reset`). |
| `0x26F5C0` | `replay_set_player` | read | `+0x28`, the player whose buttons the replay reads (from the standings overlays and `gamemodule_load`). |
| `0x26FD98` | `replay_channel_take` | read | From `machine_new_player`: the first empty of the replay's two channel slots (`+0x48C`) given a new channel ("ReplayCache", 16 bytes) and returned; 0 when both are taken. |
| `0x26FE00` | `replay_channel_give_back` | read | From the machine's destructor: the channel found among the two, deleted (flags 3), its slot cleared. |
| `0x26FEC8` | `replay_frame_evict` | read | When the frame pool runs dry (`replay_frame_alloc`): from the cursor `+0x3AC`, the first frame after it that has a successor and neither flag byte `+0x1E` nor `+0x1F` set is freed (`replay_frame_free`), the cursor left on its predecessor's successor; at the list's end it starts over from the head (`+0x3B0`), once. |

## Mistakes in other docs

- system.md's row `0x26C8D8`–`0x26CB20` gave the code map the name "playback_start\` (\`0x26C970\`)" for `0x26CB20` (a row's text taken as a name); `0x26CB20` is the stop.
- system.md calls `0x26B810` the static constructor; it is the initialiser `0x26C160` calls.

## For the port

- **The replay channel's cap** (`replay_channel_new_run`): a channel holds 4,096 runs; the next new run holds the replay (`+0x610` = 1, the countdown `+0x614` = 180) and nothing more is recorded. `ssx3_ride::game_replay`'s channel grows without bound and nothing sets `held`, so a race of more than 4,096 changes of a player's pad word records on where the game stops. To port: the cap in `Channel::record`'s new run, setting the replay's `held` and countdown.
- `snapshot_restore`'s order (above) is what a replay's end or a frame's restore puts back; the port's replay restores its own state, so only the order of the `rand` state and the two gp words matters to it ([replays.md](replays.md)).
- Nothing here touches `ssx3_ride::ai`, `ssx3_ride::pad` or `procon.rs`: the online events, the mission recorder and the trampolines aren't in the port, and need not be.
