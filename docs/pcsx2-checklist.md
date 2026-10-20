# What needs PCSX2

Every point in [deviations.md](deviations.md) (and [traces.md](traces.md)'s open columns) that the game's code doesn't settle and a session with the retail game in PCSX2 does: a value read from memory at a moment, a column the probe records on the replayable race, a picture or a sound compared. Each says what settles which row; every clause the register tags **[pcsx2]** has its item here (audit 2026-10-20). The rest of the register is code still to read or port (**[code]**), the port's accepted choices (**[accepted]**) or larger missing features (**[big]**); the earlier audits' round logs are in the repository's history.

Before a session: PCSX2 with PINE on (slot 28011), the `SSX3-Keyboard` input profile, our cheat file (`tools/pcsx2/`); `ssx3-probe` reads memory and plays scripted keys and takes over PCSX2's window while a script runs ([tuning/board.md](tuning/board.md) §2–3). Attach a trace after the AI riders are seated; Metro City is location 16. gp is `0x4A2A70`. Strike an item off here, and narrow or retire its row, with the commit that uses the answer.

## 1. Memory read with the probe at a moment

| Read | When | Settles |
|---|---|---|
| `rand`'s six words at `0x4FEA30` | As the race's load begins (the first tick the loading screen `cGameLoadScreen` is up, before `race_rng_seed` draws), from a Quick Play race entered through the front end; again at the race's first tick | *Random numbers* (a race starts from the boot state), *The race's flow* (the seats drawn from the load's first draw), *The back end* (the race generator's seed draw); then the race generator `0x4C8F48` read after the load checks the seats |
| The EE byte at `0x00000010` | Before the first race's pause menu opens Audio (a fresh boot, a race entered from the front end) | *The front end*: the audio options' remembered item, which the port starts at 0 |
| The matrix history's block (`matrix_history_merge`'s slot bytes past a list of one or two pairs) | As a rider's model is fixed up at its load (`model_finish`; [render-2.md](code/render-2.md), *A rider model's fix-up*), for two riders loaded in a row | *Rider blend weights*: what the previous model's lists leave in the block, which the port takes as zero |
| The passes' counter `0x50A4A8` against the game's tick count `0x4509CC` (read 2026-10-15, 45 s of a Quick Play race: it rose exactly 50 a second against the ticks' 60, one step on 5 ticks of 6: a 50 Hz count, the PAL display's frames, not the library's 93.75 Hz service passes; so either the address isn't the passes' counter or the passes are counted per display frame: re-read `iop-sound.md`'s *The phase* before reading again) | Any time in a race, a few seconds apart ([iop-sound.md](code/iop-sound.md), *The phase*) | *Sound effects*: the library's service passes' phase against the 60 Hz ticks, by which the port's model of the library (`ssx3_race::sound_clock`, 94 passes to 100 ticks) answers the race's questions of the sound |
| The draw policy (`0x2EE128(6)`'s result, the GameModule's half-rate flag) | Each tick through a one-player race with much on screen (a crowded start, an avalanche) | *Sound effects*: whether a console's load ever sets policy 1 in one-player play, which the port never does |
| The lightning's enable flag gp+0x1534 (`0x4A3FA4`) | Each tick across a race's finish, the replay that follows and a replay's seek (on a course whose weather has lightning: the later courses, which the user's career hasn't reached yet, 2026-10-15) | *Screen and world effects* (the lightning): the steps it turns on and off, which the port puts a step or two apart perhaps |
| The effect textures' ids (`gfx+0xF50`, the renderer's table `vfx_man_base_init` and the effects' loads fill: `spec` 46, `btrl` 55, `gltr` 68, …) and the riders' textures' (`texmgr_find`'s dynamic slots) | In a race, two players | *Sprites at the screen's edges* and *Blending*: the draw records' order by texture (`render_sort_key`) among the sprites' records and a rider's parts, which decides which of two views' kind-4 records take the view's own planes |
| The challenge group's members (natives 37–39) as `scripts_start` numbers them, with the locations linked then | At a World Circuit event's start, from free ride (and from a load straight into the event) | *The challenges and collectibles*: the members' numbering by what is streamed in |
| The player camera's eye w word (the camera object's `+0x2C`, which `cam_stream_prefetch` `0x15ED08` hands `zones_view_set` with the eye, and the zone manager's view box `+0x25C`, `+0x26C`, `+0x27C` then) | In a race, riding and through a cut to another camera | *Streaming*: the view box's w, which the walk's plane tests multiply the plane's d by and the port takes as 1 |

## 2. Probe columns on the replayable race

The race replayed from `reference/recordings/SaveStateInputRecordingIntimidator_1.p2m2` (load `…_SaveState.p2s`, play the recording; [traces.md](traces.md)) with `ssx3-probe trace` attached, so every recording rides the same race and `ride-trace` compares the new columns with the old.

| Column | Settles |
|---|---|
| Each AI rider's revenge target (in the probe since 2026-10-15: `r{slot}_revenge0`, the rider's `+0xF8`, the slot `riders_revenge` `0x10F878` set every sixth tick, −1 none; `r{slot}_revenge_on0`, `+0xF0`) | (Recorded: `det-g.csv`, 2026-10-15: (0, −1) on every row for all five, `riders_revenge`'s clear, so the field is the right one and no rider took revenge in that race; the port's set none either, no pair there standing at aggression level 4.) *The riders' AI path heading* (three of 445 path changes, on the older traces, take the revenge target's path). Record: a race in which an AI rider's revenge is on: `ai_aggression(i, j)` is j's record about i (bank by j's profile, the AI riders' bank 2), so the player (profile 0) must have raised its record about one AI rider's character to level 4 (a rival at 20 points or more: punches that crash it give 6, that wobble it 4, bumps 2 and 1, [rivals.md](code/rivals.md)), over this race or the races before it on the same save; then that rider's `r{slot}_revenge0` holds the player's index from its next sixth tick, and its path changes while it holds it are the rows to compare |
| Each AI rider's posed bones and drawn matrix (in the probe since 2026-10-15: `r{slot}_bone{i}p{parent}_{w}` from its model's bones, as the player's; `r{slot}_model_side`, `_model_fwd`, the rider's `+0x160`, `+0x170`: the world matrix `rider_pose` writes, `+0x170` its forward row, `drawn` its up) | *Random numbers* (bumps a tick early from the bodies' contact; a wall turn the game's drawn rider doesn't make, trace 11 at 636) and [traces.md](traces.md) *The random state*. (Recorded: `det-g.csv`, 2026-10-15: outside crashes and resets every AI rider's bones are the game's to a centimetre on the mean and its drawn forward to 0.2°; no bump parts the random state in that race, and no wall turn happens; `OBONES=CM` lists the rows apart, [traces.md](traces.md), *What det-g's columns settle*.) Still wanted: a trace with an AI bump a tick early or a wall turn (the older traces' cases), recorded with these columns |
| What the tumble's air turns toward and the lost board, for the player and each other rider (in the probe since 2026-10-15: `pred_dir0`–`3`, the predictor's `+0x10` with its w; the others' `r{slot}_pred_point`, `_pred_normal`, `+0x00`, `+0x20`; `tumble_air0`, `tumble_board_vel`, `tumble_board_spin`, `tumble_spin`, the tumble object's `machine+0x30`, `+0x40`, `+0x50`, `+0x60`; `lost_board_pos`, `lost_board_rot`, `lost_board_on0`, the rider's `+0x130`, `+0x140`, `+0x150`; [traces.md](traces.md)) | Recorded: `det-h.csv` (2026-10-15). Settled: the port's tumble had set its up to the ground's normal on the step it left the ground (6089), and flew on with the old landing search where `phys_tumble_launch` starts a new one in the air (6100); both ported, rider 1's tumble and lost board now within a few floats and the random state the game's throughout (traces.md, *What det-h's columns settle*). Left: the lost board's spin 50–60 floats off from its launch |

**Reading the AI's input words** (no row asks for them now: for an AI parting the code can't explain). `rider_tick_state` (`0x121068`, 18 instructions) builds the input at `sp` (`move a1, sp` at `0x121070`, and again in the delay slot at `0x12109C`, for `rider_state_step`). A cheat-file patch can point both at 16 spare bytes of the rider instead (`addiu a1, a0, OFF` at `0x121070`, where `a0` is the rider; `addiu a1, s0, OFF` at `0x12109C`), the same instruction count and cycles, so the race should run as before; a replay with the patch checked against `det-e.csv` (the places to the bit) shows it does. Open: 16 bytes of the rider (or its machine) that nothing reads or writes.

## 3. A picture compared at a place

Each from the same camera in PCSX2 and the port (`--at`/`--look`, or the race camera at a tick of the replayable race), the frame frozen (the inspection camera's G in the port; PCSX2 paused).

| Where and what | Settles |
|---|---|
| Peak 1, track 8, the start: a patch with sparkles near the camera; the sparkles' screen places | *Sparkles*: the VU1 generator's bit order (the same places mean it matches) |
| A rider's shadow on a slope, close | *Screen and world effects*: the shadow's bilinear sampling and its silhouette filled at integer sample points (its coordinates are affine, as the GS's) |
| A heavy snowfall (locations 30–48), the camera turned so a large kind-1 flake passes through the eye | *Screen and world effects*: a flake behind the eye or nearer than the near plane drawn over everything (the GS's Z held at the 24-bit top, as PCSX2 does) |
| Snow Jam's Quick Play intro, a few frames of each shot, and an intro whose camera rolls (the big air or half pipe intro, a heli flight) | *The cinematics (NIS)*: the intro as a whole (nothing compared yet), the roll's direction |
| A frame of `intro.mpc` captured from PCSX2's output, against the port's decode of the same frame | *Movies*: the IPU's own rounding against the port's decoder |
| `intro.mpc` (the title left idle) with Options → Widescreen at 16:9, once after a fresh boot and once after a race | *Movies*: whether the front end's movie fills the band or the whole frame (the viewport the renderer holds then) |
| Happiness's first visit (a new career's first free ride there): a frame of `ABC1WS.MPC` playing, its dark parts | *Movies*: whether the 3D views or the HUD show through or over the cinematic's movie |
| The options' save, then *Save complete*; the delete and load questions: which button is lit, and what Cross does | *The front end*: the popups whose default item the game leaves at 0 (item 0 is the text field's pair) |
| The character setup's outfit lists with two items at one place | *The riders' outfits*: the game's `qsort` order of equal places |
| Snow Jam's start gate, the banners hanging over the stands: what shows through a banner's thin parts | A check of the code's reading (no row: the port as the game's since 2026-10-14): the stands and crowds behind a flag hidden where the flag's alpha passes, the opaque models at or below its texture going down after it |
| A course with light points (location 8's start, the lamps at night on the later courses), the camera far enough that a light point lies past the far plane (300 m one player, 200 m two) | *Rendering, open points*: whether the GS draws a `renderer_sprite` whose Z lies past the far plane's (held, wrapped or dropped), which the port's GPU clips |

## 4. A sound compared

| What | Settles |
|---|---|
| A race song's first seconds, recorded from PCSX2's output and the port's | *Music*: the software voices mixed at 36 kHz and raised to 48 kHz by the IOP driver, against the port's mix through the same resampler and raise: the raise's rounding (the quarters by an arithmetic shift) |

## 5. The other releases ([releases.md](releases.md))

Sessions with the PAL 2.00 and NTSC-U discs (PCSX2's cheat and patch files go by the executable's CRC: `2326C5C8`, `08FFF00D`). The probe's addresses are PAL 1.00's: map them through `ssx3_formats::release::Release::at` (`.bss` included) before reading.

| What | Settles |
|---|---|
| NTSC-U: the passes' counter `0x50A4A8` against the ticks `0x4509CC` (mapped) over 30 s of a race | *Releases*: the main loop draws once a tick at 60 Hz (the port's `Pacing::frames_hz` 60) |
| NTSC-U: the screen position popup moved to its corners, pictures of the TV output against the port's | *Releases*: `gfx_frame_swap`'s NTSC DISPLAY1 (ported 2026-10-21: 2y lines of the 448; a check) |
| NTSC-U: boot holding Triangle + Cross, and not | *Releases*: when the progressive-scan prompt shows (`cFEStateProgressiveVerifyPS2`, [accepted]: read, the flag's way to the start screen's `+0x18` unread) |
| NTSC-U: a foggy stretch (Peak 3), a picture against the port's | *Releases*: the fog's one-pass depth copy on the 448-line frame (read 2026-10-21: the same buffer as PAL's two halves; a check) |
| PAL 2.00: Multiplayer's bragging rights, back to the event select and in again | *Releases*: state id 21's menu memory and the `+0x44` the back leaves (ported, `frontend::id::BRAG_V2`: a check) |
| Either: a trace (`ssx3-probe trace`, the columns mapped) of a Quick Play race on BAM 8 replayed by `ride-trace` | *Releases*: the simulation's code is the same (matched identical); a trace would confirm it |
