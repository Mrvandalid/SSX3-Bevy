# What needs PCSX2

Every point in [deviations.md](deviations.md) (and [traces.md](traces.md)'s open columns) that the game's code doesn't settle and a session with the retail game in PCSX2 does: a value read from memory at a moment, a column the probe records on the replayable race, a picture or a sound compared. Each says what settles which row. The rest of the register is code still to read or port (audited 2026-10-14, *The audit* below), or the port's own choice.

Before a session: PCSX2 with PINE on (slot 28011), the `SSX3-Keyboard` input profile, our cheat file (`tools/pcsx2/`); `ssx3-probe` reads memory and plays scripted keys and takes over PCSX2's window while a script runs ([tuning/board.md](tuning/board.md) §2–3). Attach a trace after the AI riders are seated; Metro City is location 16. gp is `0x4A2A70`. Strike an item off here, and narrow or retire its row, with the commit that uses the answer.

## 1. Memory read with the probe at a moment

| Read | When | Settles |
|---|---|---|
| `rand`'s six words at `0x4FEA30` | As the race's load begins (the first tick the loading screen `cGameLoadScreen` is up, before `race_rng_seed` draws), from a Quick Play race entered through the front end; again at the race's first tick | *Random numbers* (a race starts from the boot state), *The race's flow* (the seats drawn from the load's first draw), *The back end* (the race generator's seed draw); then the race generator `0x4C8F48` read after the load checks the seats |
| The EE byte at `0x00000010` | Before the first race's pause menu opens Audio (a fresh boot, a race entered from the front end) | *The front end*: the audio options' remembered item, which the port starts at 0 |
| The matrix history's block (`matrix_history_merge`'s slot bytes past a list of one or two pairs) | As a rider's model is fixed up at its load (`model_finish`; [render-2.md](code/render-2.md), *A rider model's fix-up*), for two riders loaded in a row | *Rider blend weights*: what the previous model's lists leave in the block, which the port takes as zero |
| A rider's attached model slots (`rider_attach_models`) and the file each slot's model came from | After a race's riders are set up | *The riders' outfits* and *Rider blend weights*: where the in-game head and hands come from (no worn item names `HeadA_H`) |
| The passes' counter `0x50A4A8` against the game's tick count `0x4509CC` | Any time in a race, a few seconds apart ([iop-sound.md](code/iop-sound.md), *The phase*) | *Sound effects*, *Sound, open points*, *Music*: the library's service passes' phase against the 60 Hz ticks |
| The draw policy (`0x2EE128(6)`'s result, the GameModule's half-rate flag) | Each tick through a one-player race with much on screen (a crowded start, an avalanche) | *Sound effects*: whether a console's load ever sets policy 1 in one-player play, which the port never does |
| The lightning's enable flag gp+0x1534 (`0x4A3FA4`) | Each tick across a race's finish, the replay that follows and a replay's seek | *Screen and world effects* (the lightning): the steps it turns on and off, which the port puts a step or two apart perhaps |
| The graphics manager's `+0x6D38` against the race camera's field of view | In a race, as the camera's fov eases (a boost, a big air) | *Screen and world effects* (the spray's level of detail): that the float the port takes is the view's fov |
| The effect textures' ids (`gfx+0xF50`, the renderer's table `vfx_man_base_init` and the effects' loads fill: `spec` 46, `btrl` 55, `gltr` 68, …) and the riders' textures' (`texmgr_find`'s dynamic slots) | In a race, two players | *Sprites at the screen's edges* and *Blending*: the draw records' order by texture (`render_sort_key`) among the sprites' records and a rider's parts, which decides which of two views' kind-4 records take the view's own planes |
| The challenge group's members (natives 37–39) as `scripts_start` numbers them, with the locations linked then | At a World Circuit event's start, from free ride (and from a load straight into the event) | *The challenges and collectibles*: the members' numbering by what is streamed in |

## 2. Probe columns on the replayable race

The race replayed from `reference/recordings/SaveStateInputRecordingIntimidator_1.p2m2` (load `…_SaveState.p2s`, play the recording; [traces.md](traces.md)) with `ssx3-probe trace` attached, so every recording rides the same race and `ride-trace` compares the new columns with the old.

| Column | Settles |
|---|---|
| Nothing new: one more recording with the columns the probe has had since 2026-10-14 (`hips_w0`, `r{slot}_hips_w0`; `near_rails0`, `near_rail_ids0`, `near_unrailed0`, `near_railmods0`, `near_flexrails0` and the others' `r{slot}_` ones) | *The riders' near sets* and *The rider's rail and stall searches* (the third list's rails apart from its lights, rider 4's post at 4060: [traces.md](traces.md), *What det-d's columns settle*); and check the state sidecar on it (*Check on the next recording*: the event, kind, mode and type, the character and stats, the collectables, the rivalries) |
| The pad cache's slots as the state step reads them (`[0x4A2220]`, both slots, each tick) | *The crouch's entry* (a press the replay builds from the samples, trace 8 at 4301; two slots in one tick, trace 14 at 2228) |
| Each AI rider's revenge target (its controller's target rider) | *The riders' AI path heading* (three of 445 path changes take the revenge target's path) |
| Each AI rider's posed bones (as the player's `bone{i}p{parent}` columns) and drawn forward (`+0x170`) | *Random numbers* (bumps a tick early from the bodies' contact; a wall turn the game's drawn rider doesn't make, trace 11 at 636) and [traces.md](traces.md) *The random state* |
| `rand`'s six words (`0x4FEA30`) in the first row | *Random numbers*: the order of the draws checked from the game's own state |

## 3. A picture compared at a place

Each from the same camera in PCSX2 and the port (`--at`/`--look`, or the race camera at a tick of the replayable race), the frame frozen (the inspection camera's G in the port; PCSX2 paused).

| Where and what | Settles |
|---|---|
| Peak 1, track 8, the start: a patch with sparkles near the camera; the sparkles' screen places | *Sparkles*: the VU1 generator's bit order (the same places mean it matches) |
| A rider's shadow on a slope, close | *Screen and world effects*: the shadow's texture coordinates (perspective in the port, affine on the GS) and its bilinear sampling |
| A heavy snowfall (locations 30–48), the camera turned so a large kind-1 flake passes through the eye | *Screen and world effects*: a flake behind the eye or nearer than the near plane drawn over everything (the GS's Z held at the 24-bit top, as PCSX2 does) |
| The options' 16:9 mode, a busy particle cloud and sparkles at the screen's sides | *Screen and world effects*: whether the particles' 64-pixel cap and the sparkles' clip row take the screen window's scales |
| The sun and the gate lights half behind a ridge or a rider | *Effects, open points*: the glows' visibility from the depth at the game's 512 × 512 pixels |
| Snow Jam's Quick Play intro, a few frames of each shot, and an intro whose camera rolls (the big air or half pipe intro, a heli flight) | *The cinematics (NIS)*: the intro as a whole (nothing compared yet), the roll's direction |
| A frame of `intro.mpc` captured from PCSX2's output, against the port's decode of the same frame | *Movies*: the IPU's own rounding against the port's decoder |
| The options' save, then *Save complete*; the delete and load questions: which button is lit, and what Cross does | *The front end*: the popups whose default item the game leaves at 0 (item 0 is the text field's pair) |
| The character setup's outfit lists with two items at one place | *The riders' outfits*: the game's `qsort` order of equal places |

## 4. A sound compared

| What | Settles |
|---|---|
| Going from the front end into a race and back (cGameLoadScreen, FELoad): the overlay music's sound (sound 13 of bank 0, `music_overlay_sound`), recorded from both | *The load screens*: which bank 0 holds between the modules, so which sound plays |
| A race song's first seconds, recorded from PCSX2's output and the port's | *Music*: the software voices mixed at 36 kHz and raised to 48 kHz by the IOP driver, against the port's mix at the output's rate |
| The crowd's cheer at a big trick near the crowd, against the tick it was asked for | *Sound effects* (the sequencer's notes up to a tick late) |

## The audit (2026-10-14)

Each row's clauses sorted: (a) settled by the game's code and portable, (b) needing PCSX2 (above), (c) a deliberate aid or something no session can match, (d) already done (the wording fixed). The riding rows (*Random numbers*' riding part, the AI's path heading and hold flag, stalls and rails, anims, the rider's states, tricks, the crouch's entry, the near sets, the rail searches, the posed board root, float rounding) are the riding agent's; their (b) items are above.

Ported or fixed this round: the cheat codes' passes and outfit items; the character select's anim on its first setup only; overlay 20's texts in its transition in; the cables a line of the 448-line frame wide (the row retired); the speech and the boot intro in the options' language; stale wording in *Sound, open points* (the pause), *The front end* (the credits' directions), *The challenges* (overlays 20 and 22), *The riders' outfits* (the lodge's shop).

Ported in the sound, scripts and cinematics round (2026-10-14): a Debounce as the instance's object, the particle lists in their wrappers' second pass; a mission's call on another location's run there and then; the crowd sequences' and speech segments' voice records; the PA's finish place from the results; one transition for the view; the library's ticks on the voices' clock; the speech channel's idle test as the driver answers it; the main stream's "wants data". Retired as inert on the disc: native 38 across locations, the events outside the missions, the algorithmic cameras, kind-7 end wipes, the 0x10 mark. The camera triggers' row has no (a) left.

The second sound, scripts and cinematics round (2026-10-14): the streams through the EE's resampler and the IOP's raise, the mixer at the SPU's 48 kHz; the speech's and the main stream's played count as the passes post it; the Boosts, crash bags and slides where the game ticks them; a cinematic's own BIG asked for as it is wanted; banks 8 and 9 in the stream's order. Left of (a) in these rows: the library's thread (timers, sequencer), one EE mix for every stream, the state step before the world, and the streaming's (the octree's roots, group members past 64).

Ported in the game-flow round (2026-10-14): World Circuit's retry (state 13, with the loading text's bit 3); each player's speech lines and the focus by place; the impacts heard in the rider's view; the draw policy's pairs for the audio frames with two players; the Give Up's finish in state 4; the movies' frame hold, first count and latency; the loading screens' overlay sound; the global save's whole options block; the boot's loading modes and card check screen (the autoload). Wording fixed: the screen mode in *The HUD* and *The front end*.

The rendering rows' round (2026-10-14): the riders' spray, sparks and attached emitters seeded from `rand_clock`; the press's hold eased out for the effects; the lens's snow cleared at a placement and under a cue interval (and the screen tint off there), at view 1's offset; the authentic render scale one sample a pixel (the lens's read-back, the glow's shrink, the sparkles' bound the game's there); the riders' queries asking gp+0x788 when the game's do; the ground sampler's own texel addresses; a flag-8 model at key 0 after the snow; the riders' levels of detail; native 92's lightning; the sparkles' clip row with the window's scales; an actor's hidden flag; the in-view box at the tick; the shadows' affine coordinates; the snowflakes' VU rounding; and, settled from the code, the fog's layers, the terrain lists' order and removals, `GenericStreamPause`. The tick's own pose for the effects is shelved: the drawn rider and the riding's pose (`ssx3_ride::pose`) part by up to 1.5 m in the air for a stance-turned rider (the spin and flip against the stance turn), which comes first.
The second rendering round (2026-10-14): the world's opaque models after the board trails (layer 4 after 3); the blended draws in the game's full key (bucket, depth key, kind, texture: the tested bucket by kind and texture, a flag grid before the riders' opaque parts, a far rider's 0x400 as key 0); one octree's roots for every kind of object (the instances, patches, light points, lights, lit instances' order, spline segments and the scripts' reach); the riders' cutscene parts drawn as their slots are shown; the board at its rider's level of detail; split screen's per-view instances, riders and levels; the trails' marks per sample and the fix-up layer's triangles in turn; the screen kept while a view isn't streamed in (the GameModule's draw read: no frame built). Moved to (b): two views' sprite order (the effect textures' ids). Left of (a) here: event-only streaming (with the riding's collision and traces), the fix-up's own depth writes, the view box through the inverse, moved instances' cells.

Ported in the second game-flow round (2026-10-14): the GameModule's leave (`race_leave`'s state 6 and 10, `gamemodule_may_leave`'s 12 ticks) and the modes' fades drawn (`mode_fade_draw` on layer 31: the race, the front end, the loading screens); the FEModule's progress calls behind FELoad; the loading text's bit 1 (`nis_player_frozen`) and its square's texture (`effects.ssh`'s `load`, the renderer's table entry 70); a popup described again as `0x1C8A80` puts it back. Settled without porting: the replay's frame pool never runs dry (d); the movies' four-speaker mode is the driver's DTS output (c); the front end's race runs by its kind's handler (wording, d).
The third game-flow round (2026-10-14): the UI's tick and the state step before the world (`hud::tick`, then the replay's tick, `hud::engine`, the music's calls, the race's step and `hud::race_posts`); the race's models spawned over the load's frames (`ModelSpawn`). Free ride's money (`trick_reward`'s kinds 0–2 paid, messages 25 and 46–48 drawn).

The fourth game-flow round (2026-10-14): World Circuit's career bests and the event's best (`score_update_bests`, `charsave_set_best`; the trick state's high-level Ubers and longest air, hold, rail and stall); `race_reset`'s cinematics stopped; the race's load in `gamemodule_load`'s order (the riders' models before 55 %); Multiplayer's trick events (handler 9: the two players, their scores ranked, `103MPStat`'s scores, the standings' pulse as `ov_standings_start` gives it); the PC's keyboard as the USB keyboard on the on-screen keyboard (its caps lock from Num Lock: off with none). Read without porting: the pad word (`player_make_input`). Left for the riding agent: the rider's own reset (`rider_restart` against `Racer::at_start`), a new heat's and an event change's riders, a crash's post, the pad word's readers.

The third rendering round (2026-10-14): the trails', ribbons' and spray's tick pose (the wording: ported with the riding's pose); `Rider+0x884` read (the hide before the AI riders' deletion); the points board's override name; money in the options' language; the view box through `mat4_inverse`; the ambience music's query; the environment map facing from the disc's box (no writer moves an instance's `+0x60`); the instances drawn by their objects (Object, AnimObject, AnimTeeter, Debounce: off the lists, moving bounds, the occluders by the sphere alone) and the lit instances asking in that draw's order; the flag-8 models at key 0x3FF before the light points; the camera triggers under the world's roots; the other stream view off at states 1's and 10's leave; only the loaded locations' lights. Left of (a) here: event-only streaming and native 68 with it, the blends' read-back and strips, the flag grids among the opaque models, the trails' fix-up depth, the snow's 12.4 range.

The fifth game-flow round (2026-10-14): the trick messages the riding step posts (`trick_name_message` from `trick_piece_end` and a scoring `trick_sequence_end`, its repeat flag, the scripts' trick event with it; a knock's crash through `trick_crash` with its knocker, 0x2D and the knocked count; the dial and the worth settled as never shown: d); a knock's crash posted to the scripts there and then; World Circuit's retry making its AI riders anew (`riders_create_ai` after the delete, their skills by the drifted difficulty); the music object kept from its first making through the front end and every race. Fixed: Next Heat and the retry hung on the standings (the replay's end taken after the reset laid the loop's frame over the race and state 13).

| Row | a | b | c | d | The (a) left, in short |
|---|---|---|---|---|---|
| Random numbers (outside riding) | 0 | 2 | 0 | 0 | |
| Course scripts | 1 | 0 | 0 | 1 | A script's read of a rider's speed after a Boost's push in the same tick (the natives' rider state through the tick). (The Boosts and the bags' RollerModifiers in group 1's list, the slides after it as group 6's, a Debounce in its object's place and the particle lists in their wrappers' second pass ported) |
| Course scripts, open points | 1 | 0 | 0 | 0 | The octree's roots with the streaming |
| The save | 1 | 0 | 0 | 1 | The Score statistics' other fields (rotations, tricks by id, ratings, pots, best sequence) and `0x12B180`'s bests at an event's entry. (`score_update_bests`, `charsave_set_best` ported: d) |
| Model lighting | 0 | 0 | 1 | 4 | (The lit instances' order as the draw asks: those their objects draw first, by their moving bounds and copies; the loaded locations' lights only, a location's closing clearing the boxes and re-picking: ported. The octree's other objects by the loaded locations: *Streaming*) |
| The riders' outfits | 0 | 2 | 0 | 8 | (The points board's override name and money by the options' language ported; the player's override and the icons' archive were: d) |
| Blending | 2 | 1 | 0 | 0 | A mesh's strips one by one; the carry by a frame read-back. (The sort key ported for the models, flag grids and riders; the sprites' and a rider's textures' ids: b) |
| Rendering, open points | 0 | 0 | 0 | 5 | (The view box through the clip matrix's inverse, the instances drawn by their objects (moving bounds, no walk of the cell), the light points after the farthest flag-8 models, the camera triggers under the shared roots: ported) |
| The cables | 0 | 0 | 0 | 1 | (Ported; retired) |
| Models' environment maps | 1 | 0 | 0 | 1 | A target in the GS's values. (The writers of `+0x60` traced: the disc's box stays, ported; the PCSX2 read dropped) |
| Board trails | 0 | 0 | 0 | 4 | (The fix-up layer's triangles against the depth its earlier ones wrote: ported; the tick's own pose: ported with the riding's pose fix) |
| Sparkles | 0 | 1 | 0 | 1 | |
| Screen and world effects | 0 | 5 | 0 | 14 | (A flake past the GS's 12.4 range or behind the eye: placed in the 12.4 coordinates, ported; its Z there taken as held at the 24-bit top, PCSX2's clamp: b. The tick's own pose: ported; `+0x884` is the hide before a rider's deletion, no appear delay: d) |
| The plants' sway | 0 | 0 | 1 | 0 | (The frames since boot: no one state stands for them) |
| Rider blend weights | 0 | 3 | 0 | 0 | (The model's slots hang on where the in-game head and hands come from, a PCSX2 read: b) |
| Rendering's small sums | 1 | 0 | 0 | 0 | The flag grids among the opaque models by texture (now before the riders' opaque parts by the kind's rank) |
| Effects, open points | 0 | 1 | 1 | 1 | (The render scales but `authentic`: the display's choice) |
| The terrain's lists | 0 | 0 | 0 | 2 | |
| Frame pacing | 0 | 0 | 1 | 0 | (Smoother than the game by choice) |
| Sprites at the screen's edges | 0 | 1 | 0 | 0 | (Two views' draw order: the effect textures' ids, a PCSX2 read: b) |
| The WorldPainter's queries | 0 | 0 | 0 | 3 | (The ambience music's query ported) |
| Streaming | 2 | 0 | 1 | 3 | Only the event's locations (with the riding's collision and the traces); native 68 outside World Circuit (after it). (State 11's view off at states 1's and 10's leave ported, state 13's wait was; EA's reader at the drive's own speed is the console's: c) |
| Sound effects | 1 | 4 | 1 | 1 | The timers and sequencer at the passes' own moments (the library's thread: needs a mixer-side voice list; counted on the voices' clock now). (The kind-20 banks in the stream's order and the records of kinds 2 and 3 ported; the bank's asynchronous load is the reader's timing: b) |
| Sound, open points | 1 | 1 | 0 | 1 | The library's ticks at their own moments on the audio thread (their clock the voices' now) |
| The race's flow | 0 | 1 | 1 | 0 | (`--ride` alone seats the fixed five: a viewer's) |
| The back end | 1 | 1 | 0 | 1 | Free ride's ways into an event (the riders' set-up against `Racer::at_start`: with the riding). (A new or retried heat's AI riders made anew as `gamestate_retry_tick` makes them: d) |
| The challenges and collectibles | 2 | 1 | 2 | 4 | Past 64 members (with the streaming); the riders kept through the event change (the AI's brains index the course's paths, which the change swaps: with the riding). (A crash's post at its phase's end, which no post of that rider's follows, and a knock's there and then: d; a mission's call ported; native 38 across locations and the events outside the missions can't differ on the disc: d; the queue's 32 written past: c) |
| Music | 2 | 1 | 0 | 2 | The library's thread; one EE mix for every stream (the movie's and the loops' too), a part ended by its post. (The EE's resampler, the driver's raise and the played count by the passes ported for the main stream and the speech; EA's stream queue, `wants_data`; its buffering is the reader's) |
| Speech | 0 | 1 | 0 | 2 | (The played count as the passes post it, a line current until its post, the idle test as the driver answers and `[0x536130]`'s writers ported; the reader's timing: b) |
| The cinematics (NIS) | 3 | 2 | 0 | 4 | The riders' own step through the intro and the near set's refresh (riding's); the effects' resets (effects'). (A script's own BIG asked for as wanted, one transition per view ported; no algorithmic camera, kind-7 end wipe nor 0x10 mark on the disc: d) |
| The HUD | 1 | 0 | 1 | 5 | `rider_restart`'s resets of the rider itself (against `Racer::at_start`: the riding's). (The trick messages' pieces ported: the knocks through `trick_crash`, the names where `trick_name_message` posts them; the dial and the worth can't show, their own slots never drawn nor asked for: d; Multiplayer's trick events, handler 9, and their standings ported, overlay 35 reached by no options table: d; `race_reset`'s cinematics stopped: d) |
| Replays | 2 | 0 | 1 | 1 | `snapshot_save`'s pieces (the back end's, the crowds', the particles', the world objects'); the pad word (`player_make_input` read in full, [replays.md](code/replays.md): the riders must read their input from it by state first, the riding's). (The frame pool can't run dry: d) |
| The front end | 8 | 2 | 0 | 8 | The race given the setup and read where the game reads it; free ride's start; the outfit cache's timing; the rider views in their layer's bucket; the attached emitters; the screen position (the graphics manager's `+0x64` not read); the card device's states; … (The USB keyboard and the music object from boot ported: d) |
| Movies | 0 | 1 | 2 | 1 | (The four-speaker mode is the IOP driver's DTS bitstream: c) |
| The load screens | 0 | 1 | 1 | 2 | (The stages in `gamemodule_load`'s order, the riders' models with the riders' manager before 55 %, and the models' spawn over frames ported: d; the FEModule's files kept rather than read again behind FELoad: c) |
| Multiplayer | 1 | 0 | 0 | 1 | The flag-8 models', the shadows' and the riders' effects' draws per view. (Each view's instances, riders and their level of detail ported) |
| **Total** | **33** | **31** | **14** | **80** | |

(The counts are of the clauses as each row words them; a long row's list runs together where one change would settle several.)
