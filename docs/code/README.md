# The game's code (`SLES_516.97`, PAL 1.0)

A catalogue of what the executable does, read in Ghidra (PLAN.md §5): one entry per function read, in our own words, with its address and the name we gave it in the Ghidra project. The port transcribes from these notes, not from decompiler output.

**Scale:** the EE's code is `.text` (`0x100000`–`0x42DC20`) and 34 small C++ sections up to `0x42E190` (`.gnu.linkonce.t.*`, the RCMP movie codec's, the only names in the file: there is no symbol table); `.vutext` (`0x42E190`–`0x43C970`) is VU microcode (`docs/formats/vu.md`, with the routines read for the effects: the trails, the environment coordinates, the sparkles), then `.data`, `.rodata` (`0x456500`), `.lit4`, `.sdata` (`0x4A0800`), `.sbss` and `.bss` (to `0x53E4DC`). `ssx3-extract code-map` finds 13,138 functions (below). gp = `0x4A2A70` (set in `entry` at `0x100008`). Allocation tags (the string passed to the allocator `0x317A98`; the retail allocator ignores it) name many objects: `RiderModel`, `RiderAnim`, `AirPredictor`, `LoadList`, `RiderSphereTree`.

**Method** (PLAN.md §4): every function gets an area (below); the game's are read top down from where the frame calls them, each recorded here when read, even when it turns out to be unrelated, so nothing is read twice. Library code gets one line per family once identified.

**Tools** (`ssx3-extract`, run from the repository's root): `code-map <exe> extracted/code-map.csv` writes every function found (its area, status, subsystem and name from these files, callers, callees, how many pointers take it, whether the port cites it) and a summary (`extracted/code-map.md`); `code-calls <exe> <address>` the function holding an address, its callers and callees; `code-refs <exe> <address>` what refers to an address (calls, jumps, data words, `lui` pairs, gp-relative accesses, which Ghidra misses); `code-strings <exe> <from> <to>` the strings each function in a range refers to; `elf-words <exe> <address> [count]` words in the image.

**Files:**
- [effects.md](effects.md): visual effects: each rider's eleven (wake, sparks, track, ribbons, glow, spray…), falling snow and weather, the sun, flares and glow, screen fades and lens splashes, and how the WorldPainter feeds them.
- [effects-2.md](effects-2.md): effects `0x2DC4D8`–`0x2F8000` read in full (2026-10-12): particles, wipes, the letterbox, light points.
- [scripts-2.md](scripts-2.md): the scripts area `0x2F8000`–`0x30C000` read in full (2026-10-12): natives and the script manager, with the port's mission natives' misreadings.
- [frontend.md](frontend.md): the front end's first half: the menu flow (`fe_flow_next`, `fe_flow_back`), the title and boot movies, options, profiles, rider select, the shop and outfits, the radio, cheats, the debug front end.
- [frontend-online.md](frontend-online.md): the front end's second half: online play (its flow only), the online leaderboards, the reward gallery and trophy rooms, the keyboard and popups, the memory-card dialogs, screen position.
- [fe-screens-1.md](fe-screens-1.md): the front end's screens `0x180578`–`0x1A7880` read in full (2026-10-12), with what the port does differently.
- [fe-screens-2.md](fe-screens-2.md): the front end `0x1A7880`–`0x1BB318` read in full (2026-10-12): mostly the online screens (accounts, personas, challenges, chat, network setup, DNAS).
- [fe-screens-3.md](fe-screens-3.md): the front end `0x1BB318`–`0x1DE0C8` read in full (2026-10-12): mostly online play and debug menus, popups, the gallery kinds.
- [fe-screens-4.md](fe-screens-4.md): the front end `0x1DE0C8`–`0x200000` read in full (2026-10-12): the states' spare copies and methods, Multiplayer mode, and the in-game overlays 18–21, 35, 39.
- [loading.md](loading.md): the world's streaming (locations on request, texture pages by distance, the paced reader, block memory), the script data and the NIS cinematics, the movies.
- [streaming-2.md](streaming-2.md): streaming `0x3A42F8`–`0x3B0000` read in full (2026-10-12): the section manager, blocks and pages.
- [saves-2.md](saves-2.md): the saves area `0x23C1B0`–`0x248000` read in full (2026-10-12): the memory card manager, save names, match set-up.
- [data-2.md](data-2.md): the data area `0x270000`–`0x2848D0` read in full (2026-10-12): blocks, script anim banks, data sources, the NIS library, replay frames.
- [nis.md](nis.md): the cinematics as they play: the players and their queues, the sequences and their tracks, the objects that bind to them, the script cameras and their places, the director, the cue lists; the race's intro.
- [gameflow.md](gameflow.md): game flow, saves and the Luno VM's set-up: the race's sixteen states, the start and the finish, pausing, the memory card and the saves' layout, the native table.
- [gameflow-2.md](gameflow-2.md): game flow `0x22C000`–`0x23C000` read in full (2026-10-12): the race states, the GameModule and the handlers.
- [luno-2.md](luno-2.md): the Luno VM `0x220000`–`0x22C000` read in full (2026-10-12): its tables, values and natives' plumbing.
- [main.md](main.md): the program's top: start-up, the 60 Hz tick, the main loop, the modes, the GameModule's tick, the riders' tick.
- [engine-2.md](engine-2.md): the system, splines, collision, models-anim, input-config and riding areas read (2026-10-12): math (atan, slerp), the sphere trees, the patch grid.
- [anim.md](anim.md): the animation system (controllers, layers, blending, the anim database).
- [rider.md](rider.md): the rider object: setup, per-frame update, pose, IK.
- [tricks.md](tricks.md): tricks, their scoring and the meter; the control map.
- [ai.md](ai.md): the AI riders: paths, events, strategies, steering.
- [crash.md](crash.md): wipeouts: what starts them, the crash state, the tumble.
- [presses.md](presses.md): nose and tail presses, pivots, butters.
- [rivals.md](rivals.md): riders against riders: bumps, punches, knocks, the AI's rivals.
- [camera.md](camera.md): the chase camera, its algorithms and controller, the ground clearance, the course camera triggers.
- [camera-2.md](camera-2.md): the camera `0x15C9A0`–`0x1797C8` read in full (2026-10-12): the controllers, algorithms, script cameras and bounds.
- [paths-input-2.md](paths-input-2.md): the AI paths and input `0x268030`–`0x270000` read in full (2026-10-12), with the replay channels.
- [replays.md](replays.md): replays: the recording (snapshots of the game and the players' pad words), the play-back by re-simulation, the replay menu, the replay cameras (the triggers' Bounded cameras, the debug selector's force), saved replays.
- [stalls.md](stalls.md): handplants and handsprings on stall spots: the jump to the spot, the arc, the balance.
- [rails.md](rails.md): catching rails, the grind state, the rail step.
- [multiplayer.md](multiplayer.md): two players on one console: handler 8's riders and seating, the view list and its split (two views side by side from the countdown to the finish), the cameras' far planes, the HUD per view (the split layout, the second view mirrored).
- [network.md](network.md): online play (lockstep with input delay, the random state shared, checksums, limits), the debug menus and their values, the Huffman codex.
- [network-2.md](network-2.md): the network area `0x255298`–`0x268030` read in full (2026-10-12): online play's lockstep and latency, lobbies, accounts, ranked races; nothing runs offline.
- [debug-2.md](debug-2.md): the tools, debug and debug front end areas read in full (2026-10-12): the menu system and the debug menus, none reachable in retail.
- [physics.md](physics.md): the board physics: the ground and air steps, the speed cap, the surface records, rider stats.
- [race.md](race.md): the race's end, results and projected times, an event's heats.
- [render.md](render.md): the renderer: the draw lists and the instance draw test, culling and occluders, the terrain's LOD and its two-pass lightmap, the models' vertex colours, render states and the GS.
- [render-2.md](render-2.md): rendering `0x3618F8`–`0x397000` read in full (2026-10-12): draw lists, the GS state, models, the Bezier manager, lights, textures and their mip distances.
- [challenges.md](challenges.md): the open mountain's goals: the rival and peak challenges (handlers 4–7, their table, the screen before), the Big Challenges' place, the collectibles (the challenge group, native 39, the saved game's bits, the explore goals); the rival time challenge and the collectibles ported.
- [events.md](events.md): the trick events (slope style, big air, half pipe): handler 0's set-up, seating and drawn AI scores, the time limit, `score_results`, their screens before and after; big air ported.
- [backend.md](backend.md): the back end: race set-up, player slots, characters and stats, the character save, results and medals, money, the career's paths, milestones and rewards.
- [backend-2.md](backend-2.md): the back end `0x140680`–`0x15C980` read in full (2026-10-12): every interface, with corrections to backend.md and what the port lacks.
- [worldpainter.md](worldpainter.md): the world triggers (sound volumes by place, impact sounds) and the WorldPainter (settings painted on the map: music, mix, ambience, camera, fog, sky, weather…).
- [worldpainter-2.md](worldpainter-2.md): the area `0x2B4000`–`0x2C8000` read in full (2026-10-12): the setting classes, the music player's tail, EA's threads, the PS2 memory card device, a LOCT table.
- [ui.md](ui.md): the UI engine, its states and screens; the HUD (its 169 layout records, flags, update and draw, trick messages); the in-race overlays (pause menus, dialogs, what pausing allows).
- [ui-2.md](ui-2.md): the UI engine, the second screens area and slides read (2026-10-12): overlays, elements, the collectibles counter.
- [remainder-2.md](remainder-2.md): the last skimmed functions read (2026-10-12): slides' statics, scattered stragglers, the tables they fill.
- [system.md](system.md): input (the pad, the input maps and their bytecode), the paths and their queries, random numbers (`rand` exactly), memory, MD5, the splines.
- [world.md](world.md): world objects (their types, modifier blocks).
- [sound.md](sound.md): the sound object, starting sounds, the 3D update, the riders' board loops and one-shots; the audio system's tick, volume categories and the duck, music (the playlist, PATH cues, big air), speech (the DJ, rider lines, the announcer) and the crowd.
- [audio-2.md](audio-2.md): the audio area `0x2848D0`–`0x2B4000` read in full (2026-10-12): the audio system, streams, banks, speech, the crowd, music and the duck.
- [iop-sound.md](iop-sound.md): the IOP's sound modules (2026-10-13): EA's driver `SNDDRV.IRX` (its threads, the AutoDMA that paces the library's service at 93.75 passes a second, the voices' key-on, key-off and end reports, the output's levels), libsd's exports, and what `SDRDRV.IRX` and `LGAUD.IRX` are.
- [media-libs-2.md](media-libs-2.md): movies, heaps and video, and EA's sound and platform libraries read or identified (2026-10-12): the movie player, voice stealing, streams, RefPack, the .ssh library.
- [speech.md](speech.md): EA's speech library (the request queue, rules, lines and their histories, its random numbers) and the game's speech around it: the anti-repeat list, channel 0's stream, the riders' lines, grunts, the announcer, the DJ at Go and its duck, the DJ's timers and banter.
- [scripts.md](scripts.md): the world scripts (Luno VM, the kind-16 blocks, events and activation, the natives) and model object animation.
- [script-objects-1.md](script-objects-1.md): the script objects `0x340E30`–`0x357F30` read in full (2026-10-12), class by class, with what the port does differently.
- [script-objects-2.md](script-objects-2.md): the script objects `0x357F30`–`0x3618D8` read in full (2026-10-12): the rest of the classes, moving rails, with what the port does differently.

**Progress:** see each file's table. Functions read so far: listed there with status (*read* = understood, *skim* = purpose known, details not). Coverage below.

## Areas

The executable is linked a module at a time, so subsystems lie in runs of addresses. These areas come from the strings each run refers to and from the functions catalogued in it (`code-strings`, 2026-10-06); the bounds are to the nearest 16 KB and get sharper as the code is read. `code-map` gives every function the area it falls in; a function in a `library` area that nothing here catalogues counts as library code.

| Range | Area | What's there (evidence) |
|---|---|---|
| `0x100000`–`0x140000` | riding | the rider: its update, physics, anims, tricks, rails, presses, stalls, crashes; the AI ([rider.md](rider.md), [physics.md](physics.md), [ai.md](ai.md), …) |
| `0x140000`–`0x15C9A0` | backend | the game's state behind the menus, "BE": races and events (`BENewRaceInt`), the economy (`BEEconInt`), the rider database (`data/be/charDB.dbl`), outfits (`Game Bolts`), rewards |
| `0x15C9A0`–`0x1797C8` | camera | the camera's algorithms, triggers and script cameras ([camera.md](camera.md); bounds from its second pass) |
| `0x1797C8`–`0x180000` | debug-fe | the debug front end (`DebugMenu`, `LobbyMenu`, the small FEModule, reached from the title's choice 1) and `FEUIInput` ([frontend.md](frontend.md)) |
| `0x180000`–`0x200000` | ui-screens | the front end's states (`cFEState…`: title, options, profiles, rider select, the shop, the radio, memory card, online lobby and accounts) and in-game overlays (`cOVState…`: pause, results, messages) |
| `0x200000`–`0x220000` | ui-screens2 | more overlays: rewards, sessions, replays, private messages, the finish |
| `0x220000`–`0x22C000` | luno | the Luno VM's registration, tables and modules (`LunoVMRegister`, `GameModule`, `FEModule`; [scripts.md](scripts.md)) |
| `0x22C000`–`0x23C000` | gameflow | loading screens, the race's start (start lights, the gate), the race ([race.md](race.md)) |
| `0x23C000`–`0x248000` | saves | the memory card manager (`MCManager`), save names, match setup |
| `0x248000`–`0x251098` | debug | debug menus: visual effects, plants, tubes, path arrows ([network.md](network.md): none reachable in retail) |
| `0x251098`–`0x255298` | heap-video | a block heap, the movie player and the video texture ([network.md](network.md)) |
| `0x255298`–`0x268000` | network | online play: the comm system, game packets, net events, the lobby, the lockstep input sync ([network.md](network.md)) |
| `0x268000`–`0x270000` | paths-input | the AI paths' queries ([ai.md](ai.md)), the pad (`cInputPad`), playback files |
| `0x270000`–`0x2848D0` | data | loading data: blocks, script anim banks, data sources, heaps (`data/scripts/scdat.big`); up to `0x2848D0` by the audio pass |
| `0x2848D0`–`0x2B4000` | audio | `SSXAudioSystem`: streams, banks, speech, the crowd, music and the duck ([sound.md](sound.md)) |
| `0x2B4000`–`0x2C8000` | worldpainter | world triggers and the WorldPainter queries (music triggers) |
| `0x2C8000`–`0x2D0000` | tools | EA's Huffman codex (packs saved replays) and the debug menu framework ([network.md](network.md)) |
| `0x2D0000`–`0x2DC000` | slides | the avalanches' and slides' nodes ([scripts.md](scripts.md)) |
| `0x2DC000`–`0x2F8000` | effects | snow, lens flares, ambient effects, the avalanche's drawing, overlap lists |
| `0x2F8000`–`0x30C000` | scripts | the script natives and runtime: tasks, tables, processes ([scripts.md](scripts.md)) |
| `0x30C000`–`0x317000` | models-anim | models and variants, animation channels and sequences, morphs ([anim.md](anim.md)) |
| `0x317000`–`0x31C000` | system | memory (the allocator `0x317A98`), random numbers (`rand`, `0x317538`), module loading |
| `0x31C000`–`0x320000` | splines | MD5, the cubic splines (`cCSICubicSpline`, `0x31D070`–`0x31DCA0`) and the heap ([system.md](system.md)) |
| `0x320000`–`0x3272D8` | input-config | the input map and its parser (`DATA/CONFIG/INPUT.MAP`), a text parser |
| `0x3272D8`–`0x340E30` | collision | sphere trees, the world's segment and sphere queries ([physics.md](physics.md), [world.md](world.md)) |
| `0x340E30`–`0x3618F8` | script-objects | the script objects: DeadNode, flex bridges, rails, fences, modifiers ([scripts.md](scripts.md)) |
| `0x3618F8`–`0x380000` | render | textures, matrices, emitters, the graphics manager, VIF buffers, grid meshes |
| `0x380000`–`0x396C88` | render-world | the terrain's grid meshes and Bézier patches (`PS2BezierMan`, `irr.dat`), lights, fonts |
| `0x396C88`–`0x3A4000` | ui | the UI framework: screens, animation, fonts, list boxes, text |
| `0x3A4000`–`0x3B0000` | streaming | the world cache, the stream manager, hull pages, world script files, video buffers |
| `0x3B0000`–`0x3B4000` | movies | the RCMP MPEG player |
| `0x3B4000`–`0x3C0000` | library: EA sound | EA's sound driver code (the audio pass, [sound.md](sound.md)) |
| `0x3C0000`–`0x3FD700` | library: EA | EA's platform code: the sound driver, PATH interactive music (behaviour the player hears: read it for Phase C), the speech library (`0x3D5FE8`–`0x3DB520`, [speech.md](speech.md)), the file system (`bigfile`, `ASYNCFILE`), threads, online play (DirtySock, `EA Login`), memory card icons |
| `0x3FD700`–`0x42E190` | library: Sony | Sony's libraries (`libdma`, `libpad`, `libcdvd`, `libmpeg`, `libmc`, `libusbkb`, TTY, the kernel's calls), the C library (newlib, `libm`) and the C++ runtime (`type_info`), the RCMP codec's sections |

## Coverage

`code-map` on 2026-10-06, after four rounds of reading (regenerate it after reading; the full list is `extracted/code-map.md`): **every game function has a row**; what is left is library code (EA's platform code apart from PATH, Sony's libraries, the C and C++ runtime), 30 library functions only mentioned, and 8 partly read. 571 cited in the port's sources.

| Status | Functions |
|---|---|
| library | 1890 |
| mentioned | 30 |
| partly read | 8 |
| read | 3814 |
| skim | 7396 |

| Area | From | Functions | Read or skimmed | Mentioned |
|---|---|---|---|---|
| riding | `0x100008` | 666 | 666 | 0 |
| backend | `0x140680` | 640 | 640 | 0 |
| camera | `0x15c9a0` | 407 | 407 | 0 |
| debug-fe | `0x1797c8` | 66 | 66 | 0 |
| ui-screens | `0x180010` | 2055 | 2053 | 0 |
| ui-screens2 | `0x200260` | 203 | 203 | 0 |
| luno | `0x220108` | 167 | 167 | 0 |
| gameflow | `0x22c068` | 268 | 268 | 0 |
| saves | `0x23c1b0` | 254 | 252 | 0 |
| debug | `0x248338` | 91 | 91 | 0 |
| heap-video | `0x251098` | 68 | 68 | 0 |
| network | `0x255298` | 400 | 400 | 0 |
| paths-input | `0x268030` | 231 | 231 | 0 |
| data | `0x270020` | 552 | 552 | 0 |
| audio | `0x2848d8` | 746 | 746 | 0 |
| worldpainter | `0x2b40b0` | 525 | 525 | 0 |
| tools | `0x2c8070` | 171 | 171 | 0 |
| slides | `0x2d00f8` | 177 | 177 | 0 |
| effects | `0x2dc4d8` | 328 | 324 | 0 |
| scripts | `0x2f8008` | 285 | 285 | 0 |
| models-anim | `0x30c0b8` | 163 | 163 | 0 |
| system | `0x317030` | 154 | 154 | 0 |
| splines | `0x31ce30` | 67 | 67 | 0 |
| input-config | `0x320000` | 96 | 96 | 0 |
| collision | `0x3272d8` | 149 | 149 | 0 |
| script-objects | `0x340e30` | 789 | 789 | 0 |
| render | `0x3618f8` | 264 | 264 | 0 |
| render-world | `0x380058` | 306 | 306 | 0 |
| ui | `0x396c88` | 244 | 244 | 0 |
| streaming | `0x3a42f8` | 325 | 325 | 0 |
| movies | `0x3b0048` | 87 | 87 | 0 |
| library: EA sound | `0x3b4090` | 183 | 183 | 0 |
| library: EA | `0x3c00b4` | 1129 | 91 | 22 |
| library: Sony | `0x3fd708` | 882 | 0 | 8 |

## Audits

PLAN.md §4 step 5: the port checked against a doc clause by clause, without a recording. Done so far:

| Date | Docs | Outcome |
|---|---|---|
| 2026-10-09 | physics.md, crash.md, rivals.md, rails.md, stalls.md, ai.md, presses.md | About 50 differences: the clear ones ported that day (the touchdown's `ground_enter`, the landing search's pick, the side grip's boost, the AI's dispatch by state, the stall's rail catch and fall, the recover bonus's timing, and others: `git log` of that date); the rest are the "open points" rows of [deviations.md](../deviations.md). presses.md found none. race.md found none outside the register. |
| 2026-10-09 | tricks.md, anim.md, camera.md, rider.md, main.md (the riders' tick) | About 40 more: ported that day where the doc settles them (the trick boost cleared by a landing's gain, the jump's bonus paid once, an object's landing leaving the air state, the rotation's rates, the camera's forward and previous normal, the catch anim's time, the air anims' swaps, the turn round's aims, `rider_place`'s up and kept ticks, the teleport's tricks, a punch seen the tick it starts); the rest the "open points" rows. |
| 2026-10-09 | scripts.md, sound.md, speech.md, nis.md, ui.md (the race HUD and its screens) | About 45: ported that day where settled (activation's event 1, touches after the objects' tick with their record before the push, the reset planes left to the scripts, the tumble loops' fade and reset, the modifiers' rate, the Uber hint's order, the intro's start with the AI on, camera 9 and marks 5/6); the rest the "open points" rows. |
| 2026-10-09 | gameflow.md, effects.md, worldpainter.md, backend.md, render.md | About 20: ported that day where settled (a new career's rivalries decayed once the characters are chosen, `gamestate_go_next` skipping a next of 0, the finish's enter stopping the cinematic, the ground colour's white start, a sun of no intensity drawing no flares, no run submitted on an event past 0x10, the sparkles' alpha test dropping no pixels, an added rider part untested; gameflow.md's retry from the pause menu corrected); the rest the "open points" rows. |

Not yet audited: ui.md's front end, frontend.md and loading.md (the port has no front end).

Parallel fixes, 2026-10-10: [reset completion](reset-completion-audit.md), [stall blends and release](stall-blends-audit.md), and [finish sounds](finish-sound-audit.md). Reviewed and integrated the three isolated changes; removed their fixed clauses from the deviation register and recorded the remaining phase-order gaps. Combined validation passes: 201 riding unit tests, executable literals, all ten unchanged trace baselines, workspace/game all-target clippy, and 20 game tests. The code map was regenerated. Audio behavior is source-checked; no live PCSX2 audio comparison was made.

Second parallel round, 2026-10-10: [same-tick air physics on reset completion](reset-air-physics-audit.md) and [pitch send thresholds](pitch-threshold-audit.md) are code fixes. The [HUD countdown and visibility audit](hud-state-audit.md) disproves three deviation claims; its existing implementation is unchanged and its catalogue is corrected. Combined validation passes with retail data: 203 riding unit tests, 63 audio tests, 48 HUD tests, executable literals, all ten trace baselines, workspace/game all-target clippy and 21 game tests. Trace 13's single over-10-cm fall-state row disappears (within-10-cm rows/stretches 5/3 → 6/4); all other scores are unchanged. The baseline follows the source's completion-tick physics order. The code map was regenerated; no live audio comparison was made.

Third parallel round, 2026-10-10: [frozen-reset smoothing](frozen-reset-smoothing-audit.md), [placement animations](placement-anims-audit.md), and [world-sound event gates](world-sound-gates-audit.md) all change source code. [Integrated validation](round3-validation.md) records the nine accepted pose/smoothing score changes, including increases; physics-mode and position scores are unchanged. Normal retail-data workspace tests, executable literals, all ten baselines, workspace/game all-target clippy and 21 game tests pass (210 riding, 63 audio, 48 HUD unit tests). Fixed clauses were removed from the deviation register; remaining smoothing, revival and event-interface gaps stay registered. Code map regenerated; temporary worktrees removed.

Fourth parallel round, 2026-10-10: [driven-air revival](air-revival-audit.md), [object hits during tumble](tumble-hit-audit.md), and [integer sound timers](sound-timer-audit.md) all change source code. The ground-tumble early return was separately confirmed correct and its false deviation removed. [Integrated validation](round4-validation.md) records all 120 accepted score deltas and independent animation-only/tumble-only replays, including increases and remaining phase/timer limits. Normal retail-data workspace tests pass with acceptance disabled: 221 riding, 63 audio and 48 HUD unit tests, executable literals and ten trace baselines. Workspace/game all-target clippy and 22 game tests pass. Code map regenerated; temporary worktrees removed.

Fifth narrow parallel round, 2026-10-10: [reaction eligibility](reaction-gates-audit.md) is the source fix. [Rail-pop projection](rail-pop-audit.md) already matches the executable; [time warning](time-warning-audit.md) depends on absent event timer/rule setup, with cache initialization still unresolved. [Validation](round5-validation.md): 223 riding unit tests, executable literals, all ten unchanged trace baselines, workspace/game all-target clippy and 22 game tests pass. No baseline acceptance. Code map regenerated; time-warning catalogue marked partly read.

Sixth narrow parallel round, 2026-10-10: [parting object hits](parting-object-audit.md), [board-less tumble](boardless-tumble-audit.md) and [held sound placement](held-sound-placement-audit.md) all change source code. [Validation](round6-validation.md): 226 riding and 25 script unit tests, executable literals, ten unchanged trace baselines, workspace/game all-target clippy and 22 game tests pass. Contact filtering and unresolved animated sound poses remain registered. No baseline acceptance or live comparison. Code map regenerated; temporary worktrees removed.

Seventh narrow parallel round, 2026-10-10: [punch direction](punch-direction-audit.md) and [Uber-grind crash gates](uber-crash-gates-audit.md) are source fixes. [Camera speed stage](camera-speed-stage-audit.md) already matches; its false deviation and catalogue formula are corrected. [Validation](round7-validation.md) records trace 10's 13 source-backed score deltas, including four increases, and the earlier-phase touchdown marker gap. Normal retail-data workspace tests pass with acceptance disabled: 231 riding unit tests, executable literals and ten trace baselines; workspace/game all-target clippy and 22 game tests pass. Code map regenerated and temporary worktrees removed; no live comparison.

The rider's section, 2026-10-10: `ground_friction` and `ground_push` re-read against the gp words ([physics.md](physics.md), *Ground-force audit*); the push's section rules, the ollie's 11–13 and the zone loop now read `Board::ground.section`, the location's index among the section records (`ssx3_formats::world::sections`, set in phase 9 as `rider_tick_effects` does), where the first port read the location id. The air normal's remaining uses stay in the register.

## Conventions

- Addresses are virtual addresses in `SLES_516.97`. Data addresses in the static image can be read from the ELF at `va − 0x100000 + 0x1000`.
- Object fields are written `Rider+0x784`: the offset from the object's start.
- Floats in the code are given as decimal values; the raw hex is given only when it matters.
