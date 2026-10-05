# Sound

The sound object, how a sound is started and placed in 3D, and the riders' sounds: the board's loops, the takeoff, the landing and the wall hit. Ported in `crates/ssx3-ride/src/sound.rs` (the logic) and `crates/ssx3-game/src/audio.rs`, `ride_sound.rs` (the 3D update and the playing). The bank format is in [`docs/formats/ea-audio.md`](../formats/ea-audio.md).

## Banks

**The world's banks** (`0x285FD0`, from `data/config/banks.inf`, section `WORLD`): MAIN 0 (`zbxsfx.bnk`), BOARD 1 (`zboard.bnk`), MOUNTAIN 2 (`mtn.bnk`), TRANSPORT 4, CROWD 5, AUX 6, TRICKY 7, LAND 10 (`land.bnk`), SPUBOARD 0x10 (`zboardSPU.bnk`); then two streams (`0x28BAD0`, 3 and 0xC). A sound is a bank and a slot (the bank's table index; vgmstream numbers only the filled slots). `data/config/snow.inf` (a small script language mapping Slip, Dig, Lean, Board and Bend to each surface's board sounds) is never named in the executable: a leftover. The other configs it reads: `crowd.inf`, `playlist.inf`, `mix.inf`, `speech.inf`, `music.inf`.

## Starting a sound

The sound object is `[gp+0x428]` (0x7780 bytes, built by `0x284990`; `0x28AEA8` returns it). A sound is described on a stack of parameter frames before it starts: `+0x1F4` the depth, then per depth: `+0x1F8` a 0x18-byte record (copied from the defaults at `+0x1DC`, which the library fills, `0x3B9B70`: byte 0 the volume 127, byte 1 0x40, byte 2 60, bytes 3–5 127, halves at `+0xC`–`+0x10` 0x1000, `+0x14` 0xFFFF), `+0x1FC` a position pointer (3D; 0 for none), `+0x20C` a flag (copy the position once instead of following it), `+0x210` the volume (0–127, clamped into the record), `+0x214` a pointer to the mix scalar (`0x287690(cat)`: `+0x62C8 + cat × 16`, the category's level × a fader × the options' volume), `+0x218` an 8-byte callback record (called every tick before the 3D update), `+0x238` the rider, `+0x23C` the listener (viewport), `+0x240`/`+0x244` the falloff and cutoff (m; `0x2A96B0(a, b)` sets both, b < 0 meaning b = a), `+0x248` four echo values (100, 0, 90, 50), `+0x24C` no attenuation if set, `+0x250` a reference volume (0x7F), `+0x254` a flag. The caller's own words: `param[1]` the bank, `param[2]` the slot. `sound_start` (`0x2903E0`) starts it (the library's `0x3B6370`) and pops the frame; the result is a voice of the voice manager.

**Categories** (`sound_queue`, `0x295350`): a ring of five-word entries (category, voice, …); when full the oldest entry's voice is stopped. `0x294D50(cat, sub)` is true while an entry of that category still plays: the wall hit isn't started then.

**Stopping**: `0x2AD318` stops a voice by handle, `0x2AB860` a voice record. Pitch is in SPU units (4096 the sample's own rate), set by `0x2ABBA0` (clamped to 0–0x3FFF, sent only when it moves by more than 0xFF); volume by `0x2ABC88`.

## The voice manager and the 3D update

The voice manager sits at the sound object's `+0x1D8` (constructor `0x2ACA30`: 3D on `+0x8E4` = 1, doppler on `+0x8E0` = 1; nothing in the game turns either off). It holds 64 voices of 0xC0 bytes (`+0x8EC`), started by `0x2ACD08` from the top frame: `+0x60` the mix scalar pointer, `+0x64` the volume, `+0x68` the position pointer, `+0x80` the rider, `+0x84` the listener, `+0x88`/`+0x8C` the falloff and cutoff, `+0x94` no attenuation, `+0x98` the reference volume, `+0xA8` the callback record; with a position, `+0x5C` = the distance now (`0x2ABA70`).

Each tick (`0x2AB4C8`, dt 0 while paused) every voice runs `0x2AB3D8`: its callback, then the **3D update** (`0x2AC590`), for a voice with a position while 3D is on:

1. **The listener** (`0x285658`, the vtable at `0x482FB8`): the position in the viewport camera's space (its matrix at `+0x40`), shifted by +25 along y and −100 along z (cm), × 0.01: the distance d (m) from a point a metre ahead of the camera. Its direction, atan2(x, z) × 65536/2π, is the azimuth (0 ahead); a second angle the elevation. With `+0x62B0` clear both are 0; a voice's `+0xA0` forces 0x4000 or 0xC000.
2. **The cutoff** (`0x2AC518`, unless `+0x94`): with a cutoff set, a playing voice beyond it is stopped (`0x2ABEA8`) and silent; a stopped one back within it is started again from the start (`0x2ABF48`).
3. **Doppler** (`0x2AB9C8`): (8000 + v) × 0.000125 with v = (last d − d)/dt clamped to ±894.08 m/s; 1 on the first tick. **The pitch becomes doppler × 4096** (`0x2ABBA0`), replacing what the callback set the same tick, so the board loops' pitch curves (below) don't reach the SPU while 3D is on. Read, not yet heard in PCSX2 (the voice's `+0xB0` holds the last pitch sent).
4. **The azimuth** goes to the library (`0x2ABAB8`, sent when it moves by more than 0x1FF; `0x3B8750` adds the patch's own pan and clamps the elevation to ±0x4000). The library makes each output channel's gain from tables built at run time (`0x3BC010`: a byte per azimuth/256 per speaker; between two speakers sin and cos, `0x3BBB50`); the speaker angles for stereo weren't found (filled at run time).
5. **The volume** (`0x2AB940`): the callback's × ((R − d′)/R)², d′ = max(d − 0.5, 0), R the falloff (30 if 0), 0 from R on; × 127 / the reference volume if that isn't 127; clamped to 0–127; × the mix scalar.
6. The distance is kept for the next tick.

The mix: `mix.inf` sets every category to 100 in mix 0; the port takes the scalar as 1.

## The riders' board loops

**Started** for every rider by `board_sound_start` (`0x292778`, from `0x292700`, which stops all first): the physics mode at `Rider+0x760`/`+0x764`, the surface class at `+0x768`/`+0x76C`, then three voices. Each starts silent, mix category 6, at `Rider+0x110`, falloff and cutoff 100 m.

**What they read** (`Rider+0x750`–`+0x75C`), set only by the ground step (physics mode 0) and held otherwise: `+0x75C` the speed / 3333.33 (120 km/h), clamped to 0–1 (`ground_post_step`, `0x13F178`, after its takeoff check); `+0x754` |the lean| (`+0x1F0`), `+0x750` |the brake| (`+0x214`); `+0x758` max(0, −height / the spring's second length) (`ground_spring`, `0x13C878`). A rider driven by its interface instead (`Rider+0xAC4` set; `0x1242B0`, from `0x120FFC`) sets them from its own ground probe.

**The class** (`0x291438`): the surface (`Rider+0x438`; in physics mode 4 the rail's, the sound object's `+0x598C`, set by the catch from `rail_find`'s hit) → 1 → 2; 2, 3, 13 → 1; 4 → 3; 7, 8, 18 → 7; 9 → 5; 10 → 4; 11 → 8; else 0. **The group** (`0x2931F8`): class 0 → 0; 1, 2 → 1; 3 → 2 on a rail, else 0; 4–8 → 2; 9 and up → 0. **The bank** (`0x2914E0`): SPUBOARD up to class 3, BOARD above.

**The curve** (`sound_curve`, `0x290880`): ten floats, five xs then five ys; the first i (0–3) with xs[i] ≤ x < xs[i+1] interpolates; otherwise ys[0] below xs[0], ys[4] from xs[4] on, 0 between (some curves' xs go back). Values truncate to ints.

| Voice | Starter, callback | Who | Slot |
|---|---|---|---|
| A | `0x2914F8`, `0x2929E0` | human | SPUBOARD 0 |
| B | `0x2919B0`, `0x292AC8` / `0x292C20` | human / AI | class × 8 + 4 / + 6 |
| C | `0x292230`, `0x292D40` | human | class × 8 + 3 |

Each callback starts from volume 0, pitch 0x40, and ends silent in physics mode 2 or while paused (`gp−0x6A0` bit 0, or `0x26FFA8`).

- **A** (`0x292E90`): in mode 0 only, volume = curve `0x482468`(speed), pitch = curve `0x482490`(speed) × 4096; silent past the finish (`Rider+0x470` ≥ 0).
- **B, human**: in modes 1 and 5 silent, and a class of group 2 becomes 9 (the next ground restarts the loop). Otherwise a new class is stored, the voice stopped and started again on the new class's slot (silent that tick); the same class sets it by group (`0x292FB8`).
- **B, AI**: in modes 0 and 4 only: a new class restarts it, then the group functions run on the old (stopped) voice, so the new one is silent a tick (`0x293078` → the same functions).
- **B's group functions** (`0x293260`, `0x293468`, `0x293670`): x = press × (1 − (lean + brake)), × speed × 10 below 0.1 speed; more than 0.1 from the last value (the sound object's `+0x59B8`, one per player index, the interface's `+0x3C`) it moves a quarter of the way; volume and pitch by group: curves `0x4824E8`/`0x482510`, `0x482538`/`0x482560`, `0x482588`/`0x4825B0`.
- **C**: as B for you (class at `+0x76C`, `0x293138`). y = lean + brake (group 1: × speed × 10 below 0.1 first); more than 0.1 from the last (`+0x5990`) it falls by half the gap or rises by an eighth. Group 0: volume `0x4825D8`(y), pitch `0x482600`(press); group 1: `0x482628`(y), `0x482650`(press); group 2: volume 127, pitch `0x482678`(press); groups 0 and 2 scale the volume × speed × 10 below 0.1.

## One-shots

- **Takeoff** (`0x293E98`): from `ground_post_step` (the board left the ground: mode 1 set), `state_crouch_input` (an ollie), `press_ollie` and `rail_post_step` (off a rail). The focused rider only (`0x285AC0`). Stops the last takeoff (`+0x5FBC`) if it still plays; LAND class × 8 + 2 (the class as the mode is already 1: the ground's), volume clamp(speed × 127, 64, 127), mix 6, at `Rider+0x110`, no distances set (falloff 30, no cutoff). Then `0x2943A0`: the landing predictor's kind (`+0x788 +0xAC`, 1 or 3) picks a crowd/music cue (`0x2945A8`, `0x29F9F0`; above 2 s of predicted air `0x2A7130`).
- **Landing** (`0x2945F8`, the air time or score as a float): from `rider_land_tricks` (`0x10EAF4`, every clean landing, on the snow or catching a rail) and the get-up (`0x12D8C0`, below). For the focused rider a crowd cue by that float (≤ 0, < 0.25, < 0.65, else). An AI rider is heard only within 100 m (`0x288868`). Volume = curve `0x4826A0`(`Rider+0x770`, the speed into the ground, set by `air_touchdown`), 0–127; LAND class × 8 + 1 (human) or + 5 (AI); stops the last landing (`+0x5FB8`, shared by all riders); falloff and cutoff 30 m.
- **Wall hit** (`0x2986D0`, from `ground_body_collide` at `0x13F810`): the human rider only, not while a category-6 sound plays; MAIN 54, the default volume (127), mix 5, falloff and cutoff 100 m, at `Rider+0x110`; queued as category 6.

- **Countdown** (`0x29C148(count)`, no position, skipped for a second viewport): MAIN 78 at the default volume, mix 5; as the countdown begins (`0x2349A8`, count 3) and from the per-tick countdown (`0x234B40`) whenever the timer's ticks left (`[gp−0x4A8] +0xC +0x1C`) are a multiple of 60 (count = ticks / 60). Count 3 and count 1 also cue the music (`0x2B3A70`; `0x28D1B0`, `0x28CCC0`, `0x2B3798`).
- **Go** (`0x29C4D8`, when the timer runs out and the gates open): MAIN 94 at 127, mix 9, no position; it also starts the race's music and crowd (`0x28DC30`, `0x2A2E98` or `0x2A3128`…, `0x295678`).

- **Boost** (`0x298AB8(sound, rider, pressed)`, from `rider_boost` as a boost begins: held, meter left, no boost yet): the human rider only, no position, mix 9. First it cancels the timers of record `0x4A3040` (`0x2ADB08`; its callback `0x298AB0` just returns 1). The first boost of the race (`+0x59E4` = 0) starts MAIN 122, a loop (21,140–91,027 of 107,464 samples) kept at `+0x59E0`, which only the race's sound resets stop (`0x292870`, `0x286ED8`); `BoostPressed` (pad bit 16) adds MAIN 74; `+0x59E4` counts up. **Pressed with the meter empty** (`0x299090`): MAIN 108, the same way.
- **Trick level** (`0x299360`, from the rider's messages `0x117FE0` as the level timer `+0x2F0` starts): the human rider, before the finish (`Rider+0x470` < 0): a timer (`0x2AD9C8`) plays MAIN 107 at 127, mix 9, 400 later (ms, taken); a crowd cue by the level (`0x2A3928`: 16 at level 10, 4 below 5, else 8); the `0x4A3040` timers cancelled, and with no boost yet this race one set for 3000 (it does nothing when it fires).

- **Crash impact** (`0x296038`, from `rider_crash` at `0x10EBB8` as a crash starts, and from `crash_phase_air` at every hit, whether the rider then lies still or tumbles on): an AI rider's only within 100 m; volume by curve `0x482710` of `Rider+0x770` (127 throughout); on surfaces 2 and 3 LAND 9, elsewhere MAIN 48 + (r & 0x7FFF) × 3 / 0x7FFF with r from the sound object's generator (`0x2ADC88`); mix 5, at `Rider+0x110`, no distances.
- **Tumble loops** (`0x296590`, `0x296BA8(sound, crash)`): as phase 2 begins, at the end of the crash anim on the ground (`crash_phase_anim`) or an air tumble's touchdown: by the tumble's category (`0x311810` on layer 2), sliding (0x1D) or boardless (0x19) MAIN 51 (a loop, 1,848–30,911), rolling (0x1C) MAIN 52 (a loop, 0–76,775); an AI rider's within 100 m; 127, mix 5, at the rider, a callback record that does nothing (`0x4A3048`, `0x4A3050`: for the stop-all); the voice at `Rider+0x774` / `+0x778`, none started while one is held. Every exit from phase 2 (`crash_phase_ground` at `0x12D484`: reset, lie still, get up, back to the air) stops both (`0x296B48`, `0x297160`; `0x2AD318` with 0.75 in f12, a fade), as do the reset to the course (`0x299F48`), two script natives (`0x29D408`, `0x29D8D8`) and the race's sound resets.
- **Recover taps** (`0x29E2B8(meter, sound, rider)`, from `state_crash` when a press leaves the meter below 1): the human rider; MAIN 95 at 127, mix 9, no position, the record's pitch (`+0xC`) 0x1000 + (int)(min(meter, last) × 5) × 0x50, then last = meter (per player at `+0x6080`, cleared as the crash starts by `0x29E2A0` from `0x12CA68`). **Recovered** (`0x29E698`, a press that fills the meter): MAIN 96 at 127, mix 9, once (only if last ≠ 1; then last = 1).
- **Got up** (`crash_phase_get_up` at `0x12D8C0`, at the get-up's end): the landing sound with 0 as its float (the crowd cue for ≤ 0), at the last impact's volume.

- **Rider effects** (`0x29CC00(sound, kind, rider, amount)`): with a rider, the human one only; no position, mix 9, the default volume; kind 0 (`rider_speed_boost`, the speed boost pads) MAIN 112, 1 (`rider_trick_boost`) 113, 2 (`0x10E830`, a trick multiplier's meter gain) 117, with a crowd cue at amounts 2, 3, 5, 10 (`0x2A3BE0` 1, 2, 4, 8), 3 (`0x10E8B8`) 118, else 116 (kind 4, from `0x2308E8` and `0x244AC4`, no rider).

- **Tweak or Uber** (`0x29A258`, from `grab_state` at `0x13564C`, after it plays the tweak's anim, `0x1501A8`, or the Uber's, `0x150208`): the human rider, MAIN 119, mix 9, no position.
- **Not used in a race**: the anim-marker sounds (`0x125448`, from `0x123E0C`): only for a rider driven by its interface (`Rider+0xAC4`, the cutscenes'): each of the anim's sound events (a list at the clip's `+0xC`: an id, a frame, a voice index 0–3, a volume) at its frame, the id resolved through the character's table (`0x280270`, `Rider+0x6D0`) to a bank and slot, mix 4, at the rider; the four voices at `Rider+0xB08`.

- **Knocks between riders** (`rider_knock`'s rivalry events, by bump or punch, for a wobble or a crash: `0x10E228`/`0x10E2E8` bump, `0x10E3A8`/`0x10E468` punch; each also cues the riders' speech, `0x2A0758`, and the rivalry tally, `0x155C60`): a **bump** (`0x2981B0(sound, knocked, hitter)`) when either is the human rider, the knocked one within 100 m (`0x288868`, `0x288930`) and no category-7 sound plays: MAIN 54 at curve table 1 (`0x290938(x, 1)`: `0x4454C0`, xs 100, 1000, 2000, 4000, 4000, ys 20, 70, 100, 127, 127) of |v_knocked + v_hitter| (the interfaces' `+0x14`, truncated), mix 5, at the knocked rider, 100 m both ways, queued as category 7. A **punch** (`0x297E60(sound, puncher, victim)`) when either is human and no category-5 sound plays: MAIN 90 at the default volume, mix 5, at the puncher, queued as category 5. A punch that crashes: also `0x298A28` (a human puncher hears MAIN 114 at 127, mix 9, after a 250 timer) and the puncher's meter gains (`rider_meter_add` kind 2).

## World sounds

The world scripts' sound natives (`ssx3_script::world::ScriptSound`), parameters 0 the instance (−1 the current one), 1 the sound's number (0 none), 2 for 31 an object; defaults all −1 (`0x4FB508`, `0x4FB518`, `0x4FB528`). A number picks the bank: below 100 MOUNTAIN (`Mtn.bnk`) n, 100–149 bank 8 and 150–199 bank 9 (n − 100, n − 150; banks the world list doesn't load), from 200 TRANSPORT n − 200. Number 102 plays only when the game state's first word (`0x144BC0`) is set. Nothing plays while the sound object's `+0x62A8` is set.

- **Native 30** (`0x2FFC28` → `0x2971C8`): once at the instance's place (its `+0x40`, copied), unless a sound queued under the instance as its category still plays; 127, mix 5, 300 m both ways, the reference volume 80; queued with the instance as category.
- **Native 31** (`0x2FFDD0` → `0x297678`): held on the instance, in one of 30 slots at the sound object's `+0x5A00` (0x30 bytes: in use, the instance, the object, the place, the number, the voice); the same number already on the instance is stopped first. The place: object −1 the instance object's matrix (vtable `+0xC4`, its translation), else that sub-object's (`+0xD4`, `+0xEC`) or the instance's `+0x40`; refreshed every tick (`0x297CC0`). 127, mix 5, 300 m, reference 80; number 201 with the state at 8, 400 m and reference 50. The cable cars hold 217 (TRANSPORT 17).
- **Native 73** (`0x2FFF88` → `0x297BE0`): stops the instance's slot holding that number.
- **Native 107** (`0x306B90`): a gate test (`0x30BCE8` on three instances and the player's movement object, by distances × 1.5); when it gives 1, number 92 (MOUNTAIN 92) once at the second instance. The port's runtime doesn't run it.
- **Slides** (`0x29DC18(sound, on)`, from the slides' start and end, `0x2D7F40`, `0x2D971C`): a count of slides under way (`+0x6040`); the first starts bank 8 slot 2, at a volume from `0x29E160` and a place between the slides nearest the focused rider (`slides_near`), mix 5, 100 m both ways, no attenuation flag (`+0x24C` = 1), callback record `0x4A3068`; the last stops it (a 2.0 fade) and the voices of that record. Not ported: bank 8 isn't in the world's list (nor is 9), so where it comes from is still to read.
- **Ambient emitters** (`sound_emitter_update`, `0x2A4BB0`, from `0x2A6A70`; the manager at `[gp+0x620]`): weighted points blended into up to three voices; the banks of birds, animals and machines in `AUDIO.BIG`. Not read further.

## The port

`ssx3_ride::sound::BoardSounds` keeps the readings, classes and smoothed values and gives each loop's bank, slot, volume and pitch per tick; `ride_sound.rs` starts and restarts the voices and runs `audio::Spatial` (the 3D update) against the chase camera. Its choices: the sound tick runs with the race at 60 Hz (the game's runs once a frame); the camera space is taken as x right, y down, z ahead (the listener 25 cm above and 1 m ahead of the eye); stereo pan = sin(azimuth), equal power; volume linear to 0.7 at 127; the mix scalar 1; the countdown 3 s (beeps at 3, 2 and 1 s left); a rail's surface 4 (the port's rails carry none); the smoothing per rider; rider 0 is the human and the focus; the crash impacts' generator is the port's (`crash::random`); the tumble loops stop at once.

## Open

- Hear the pitch override in PCSX2 (the voices' `+0xB0` while riding).
- The library's volume scale and stereo speaker angles.
- The rails' surface; what the AI interface's `+0x3C` (player index) returns.
- Banks 8 and 9 (the slides' and some world sounds'); the other events: native 107 and the ambient emitters (above), `0x29D608` (from `0x306FBC`), voice lines (`0x29FCA8` a reaction's, `0x2A0000` leaving a crash); music (`0x28D6B0`, zones `0x2895D0`).

## Functions

| Address | Name | Status | Notes |
|---|---|---|---|
| `0x285FD0` | — | read | The world's sound banks. |
| `0x28AEA8` | `sound_object` | read | The sound object (`[gp+0x428]`). |
| `0x284990` | — | skim | Builds it (0x7780 bytes); installs the listener vtable `0x482FB8`. |
| `0x285658` | `sound_listener_place` | read | Above, 3D update step 1. |
| `0x287690` | `sound_mix_scalar` | read | `+0x62C8 + cat × 16` (category 4 with a sub-index: `+0x636C`). |
| `0x2903E0` | `sound_start` | read | Starts the top frame's sound; returns the voice. |
| `0x2A96B0` | `sound_set_distances` | read | Falloff and cutoff for the top frame. |
| `0x295350` | `sound_queue` | read | The category ring. |
| `0x294D50` | `sound_category_playing` | read | Above. |
| `0x290880` | `sound_curve` | read | Above. |
| `0x291438` | `board_sound_class` | read | Above. |
| `0x2914E0` | `board_sound_bank` | read | Above. |
| `0x2931F8` | `board_sound_group` | read | Above. |
| `0x292700` | `board_sounds_start_all` | read | Stops all, starts each rider's. |
| `0x292778` | `board_sound_start` | read | Above. |
| `0x2914F8`, `0x2919B0`, `0x292230` | `board_voice_a/b/c_start` | read | Above. |
| `0x2929E0`, `0x292AC8`, `0x292C20`, `0x292D40` | `board_voice_*_tick` | read | The callbacks: A, B human, B AI, C. |
| `0x292E90` | `board_voice_a_params` | read | Curves by speed in mode 0. |
| `0x292FB8`, `0x293078`, `0x293138` | — | read | B human, B AI, C: by group. |
| `0x293260`, `0x293468`, `0x293670` | `board_carve_g0/1/2` | read | B's groups. |
| `0x293878`, `0x293898`, `0x2938B8` | — | read | Thunks to B's groups (the AI's). |
| `0x2938D8`, `0x293AE8`, `0x293CF0` | `board_edge_g0/1/2` | read | C's groups. |
| `0x293E98` | `sound_takeoff` | read | Above. |
| `0x2943A0` | — | skim | The takeoff's crowd/music cue. |
| `0x2945F8` | `sound_landing` | read | Above. |
| `0x2986D0` | `sound_wall_hit` | read | Above. |
| `0x29C148` | `sound_countdown` | read | Above. |
| `0x29DC18` | `sound_slide` | read | Above. |
| `0x2971C8` | `sound_world_once` | read | Native 30's sound. |
| `0x297678` | `sound_world_attach` | read | Native 31's. |
| `0x297BE0` | `sound_world_detach` | read | Native 73's. |
| `0x2FFC28`, `0x2FFDD0`, `0x2FFF88`, `0x306B90` | `native_sound`, `native_sound_attach`, `native_sound_detach`, `native_gate_sound` | read | Natives 30, 31, 73, 107. |
| `0x30BCE8` | — | skim | Native 107's gate test. |
| `0x2981B0` | `sound_bump` | read | Above. |
| `0x297E60` | `sound_punch` | read | Above. |
| `0x298A28` | `sound_knockout` | read | Above. |
| `0x290938` | `sound_curve_table` | read | `sound_curve` on table `0x445498` + index × 0x28. |
| `0x10E228`, `0x10E2E8`, `0x10E3A8`, `0x10E468` | `rivalry_bump_wobble`, `rivalry_bump_crash`, `rivalry_punch_wobble`, `rivalry_punch_crash` | read | Above. |
| `0x29A258` | `sound_grab_tweak` | read | Above. |
| `0x125448` | `rider_anim_sounds` | read | Above (cutscene riders). |
| `0x29CC00` | `sound_rider_effect` | read | Above. |
| `0x296038` | `sound_crash_impact` | read | Above. |
| `0x296590`, `0x296BA8` | `sound_tumble_slide`, `sound_tumble_roll` | read | Above. |
| `0x296B48`, `0x297160` | `sound_tumble_slide_stop`, `sound_tumble_roll_stop` | read | Stop the loops (a 0.75 fade). |
| `0x29E2B8` | `sound_recover_tap` | read | Above. |
| `0x29E698` | `sound_recovered` | read | Above. |
| `0x29E2A0` | `sound_recover_clear` | read | Clears the last tap's meter. |
| `0x298AB8` | `sound_boost` | read | Above. |
| `0x299090` | `sound_boost_empty` | read | Above. |
| `0x299360` | `sound_trick_level` | read | Above. |
| `0x2ADB08` | `timer_cancel` | read | Cancels the voice manager's timers (0x30 of 0x2C bytes at `+0x98`) with a given callback record. |
| `0x2AD9C8` | `timer_sound` | skim | A timer that plays a sound later: (delay, record, mix, bank, slot, volume, …). |
| `0x292870` | `sounds_stop_all` | read | Stops the board loops by callback record, cancels the boost timers, stops the boost loop. |
| `0x29C4D8` | `sound_go` | read | Above. |
| `0x234B40` | `race_countdown_tick` | read | Beeps on whole seconds; at 0 the gates open. |
| `0x2A9078` | — | read | The parameter stack's constructor: the per-depth arrays, the defaults from `0x3B9B70`. |
| `0x3B9B70` | — | read | Library: a sound record's defaults (volume 127). |
| `0x2ACA30` | `voice_manager_construct` | read | 3D and doppler on. |
| `0x2ACD08` | `voice_start` | read | A voice from the top frame. |
| `0x2ABA70` | `voice_distance` | read | `+0x5C` = the listener distance. |
| `0x2AB4C8` | `voice_manager_tick` | read | Every voice: `0x2AB3D8`. |
| `0x2AB3D8` | `voice_tick` | read | Callback, then the 3D update. |
| `0x2AC590` | `voice_update_3d` | read | Above. |
| `0x2AC518` | `voice_cutoff` | read | Above, step 2. |
| `0x2AB9C8` | `voice_doppler` | read | Above, step 3. |
| `0x2AB940`, `0x2AB9A8` | `voice_attenuate` | read | Above, step 5 (and its wrapper). |
| `0x2ABAB8` | `voice_set_azimuth` | read | Above, step 4. |
| `0x2ABBA0` | `voice_set_pitch` | read | Clamped, sent on a change over 0xFF. |
| `0x2ABEA8`, `0x2ABF48` | `voice_pause`, `voice_restart` | read | The cutoff's stop and restart (from the start). |
| `0x2AB860` | `voice_stop` | skim | Stops a voice record. |
| `0x3B8750` | — | read | Library: azimuth and elevation into the voice; `0x3C3430` remakes its channel gains. |
| `0x3BC010`, `0x3BBB50` | — | read | Library: gains from the per-speaker tables; sin/cos between speakers. |
| `0x1242B0` | — | read | An interface-driven rider's ground probe; sets the sound readings. |
