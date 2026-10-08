# Sound

The sound object, how a sound is started and placed in 3D, and the riders' sounds: the board's loops, the takeoff, the landing and the wall hit. Since 2026-10-06 also the audio frame, the categories and mix, the music (songs, playlist, PATH, zones), the speech (DJ, rider lines, grunts, PA, announcer), the crowd and the audio's lifecycle (first pass over `0x280000`–`0x2B4000` and `0x3B4000`–`0x3C0000`); since the second pass also the rest of the audio area, the WorldPainter's mix and ambience layers, and EA's PATH interactive music with its platform layer (`0x3CF780`–`0x3D5FE0`, `0x2ADCF0`–`0x2AF560`). Ported in `crates/ssx3-ride/src/sound.rs` (the logic) and `crates/ssx3-game/src/audio.rs`, `ride_sound.rs` (the 3D update and the playing). The bank format is in [`docs/formats/ea-audio.md`](../formats/ea-audio.md).

## Banks

**The world's banks** (`0x285FD0`, from `data/config/banks.inf`, section `WORLD`): MAIN 0 (`zbxsfx.bnk`), BOARD 1 (`zboard.bnk`), MOUNTAIN 2 (`mtn.bnk`), TRANSPORT 4, CROWD 5, AUX 6, TRICKY 7, LAND 10 (`land.bnk`), SPUBOARD 0x10 (`zboardSPU.bnk`); then two streams (`0x28BAD0`, 3 and 0xC). A sound is a bank and a slot (the bank's table index; vgmstream numbers only the filled slots). `data/config/snow.inf` (a small script language mapping Slip, Dig, Lean, Board and Bend to each surface's board sounds) is never named in the executable: a leftover. The other configs it reads: `crowd.inf`, `playlist.inf`, `mix.inf`, `speech.inf`, `music.inf` (one `.inf` reader for all, `0x2A7520`–`0x2A7E00`, below).

**The other banks** (2026-10-06): the front end loads `[FE] MAIN` (`SSX3Menu.bnk`) into bank 0 (`audio_fe_enter`). The grunt banks (`grunt_banks_load`, `0x29F120`): bank 14 the first rider's character, `data/audio/GRNT_<x>.bnk` by its slot (0 `mob`, 1 `kao`, 2 `ari`, 3 `mac`, 4 `zoe`, 5 `grf`, 6 `eli`, 7 `nat`, 8 `psy`, 9 `vig`, else `none`), bank 15 `GRNT_AI.bnk` for everyone else. Bank 3 is a zone bank the WorldPainter swaps (`zone_bank_load`, `0x29B540`: `data/` + base path + name + `.bnk`, loaded asynchronously when the name changes; −1 while loading). Banks 8 and 9 are used by the thunder (8, slot 16), the zone loop (9, slot 0) and the slides; who loads them is still open. The bank manager keeps a 0x60-byte record per bank at its `+0xACC` (`+0` the state: 0 empty, 1 loaded, 2 loading; `+4` an id the voices carry). Leaving a race unloads banks 0–16 except 13 and the streams 3 and 12 (`audio_race_unload`).

## Starting a sound

The sound object is `[gp+0x428]` (0x7780 bytes, built by `0x284990`; `0x28AEA8` returns it). A sound is described on a stack of parameter frames before it starts: `+0x1F4` the depth, then per depth: `+0x1F8` a 0x18-byte record (copied from the defaults at `+0x1DC`, which the library fills, `0x3B9B70`: byte 0 the volume 127, byte 1 0x40, byte 2 60, bytes 3–5 127, halves at `+0xC`–`+0x10` 0x1000, `+0x14` 0xFFFF), `+0x1FC` a position pointer (3D; 0 for none), `+0x20C` a flag (copy the position once instead of following it), `+0x210` the volume (0–127, clamped into the record), `+0x214` a pointer to the mix scalar (`0x287690(cat)`: `+0x62C8 + cat × 16`, the category's level × a fader × the options' volume), `+0x218` an 8-byte callback record (called every tick before the 3D update), `+0x238` the rider, `+0x23C` the listener (viewport), `+0x240`/`+0x244` the falloff and cutoff (m; `0x2A96B0(a, b)` sets both, b < 0 meaning b = a), `+0x248` four echo values (100, 0, 90, 50), `+0x24C` no attenuation if set, `+0x250` a reference volume (0x7F), `+0x254` a flag. The caller's own words: `param[1]` the bank, `param[2]` the slot. `sound_start` (`0x2903E0`) starts it (the library's `0x3B6370`) and pops the frame; the result is a voice of the voice manager.

**Categories** (`sound_queue`, `0x295350`): a ring of five-word entries (category, voice, …); when full the oldest entry's voice is stopped. `0x294D50(cat, sub)` is true while an entry of that category still plays: the wall hit isn't started then. Each audio frame in a race `sound_queue_tick` (`0x294F30`) keeps the entries whose voice still plays (voice 0: always) and whose deadline (the third word, in the voice manager's frame count `+0x260`; −1 none) hasn't passed; a passed one with its fourth word set has its voice stopped. `sound_queue_set_deadline` (`0x295678`) rewrites the deadline of a category's entries.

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

The mix scalar a voice carries is its category's (below, *Categories and the mix*); the port applies it (`ssx3_audio::mix`, `audio::Mixer`).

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

- **Takeoff** (`0x293E98`): from `ground_post_step` (the board left the ground: mode 1 set), `state_crouch_input` (an ollie), `press_ollie` and `rail_post_step` (off a rail). The focused rider only (`0x285AC0`). Stops the last takeoff (`+0x5FBC`) if it still plays; LAND class × 8 + 2 (the class as the mode is already 1: the ground's), volume clamp(speed × 127, 64, 127), mix 6, at `Rider+0x110`, no distances set (falloff 30, no cutoff). Then `takeoff_cue` (`0x2943A0`): once the landing predictor has an answer (its state `+0x788 +0xAC` 1 or 3) it asks for the rider's takeoff line (`speech_takeoff_line`, below) and, for the focused rider of its view with more than 2 s of predicted air (`+0x98`), the crowd's anticipation (`crowd_anticipate`); with no answer yet it sets the player's retry flag (`0x2945A8`, `+0x59E8` + 4 × player), which the audio frame retries while racing (`takeoff_cue_retry`, race phase 4) and clears otherwise (`takeoff_cue_clear`).
- **Landing** (`0x2945F8`, the air time or score as a float): from `rider_land_tricks` (`0x10EAF4`, every clean landing, on the snow or catching a rail) and the get-up (`0x12D8C0`, below). For the focused rider a crowd cue by that float (≤ 0, < 0.25, < 0.65, else). An AI rider is heard only within 100 m (`0x288868`). Volume = curve `0x4826A0`(`Rider+0x770`, the speed into the ground, set by `air_touchdown`), 0–127; LAND class × 8 + 1 (human) or + 5 (AI); stops the last landing (`+0x5FB8`, shared by all riders); falloff and cutoff 30 m.
- **Wall hit** (`0x2986D0`, from `ground_body_collide` at `0x13F810`): the human rider only, not while a category-6 sound plays; MAIN 54, the default volume (127), mix 5, falloff and cutoff 100 m, at `Rider+0x110`; queued as category 6.

- **Countdown** (`0x29C148(count)`, no position, skipped for a second viewport): MAIN 78 at the default volume, mix 5; as the countdown begins (`0x2349A8`, count 3) and from the per-tick countdown (`0x234B40`) whenever the timer's ticks left (`[gp−0x4A8] +0xC +0x1C`) are a multiple of 60 (count = ticks / 60). Count 3 and count 1 also cue the music (`0x2B3A70` `music_fade_out`; `0x28D1B0` `music_pick_race_song`, `0x28CCC0` `music_start_race`, `0x2B3798` `music_pause`).
- **Go** (`0x29C4D8`, when the timer runs out and the gates open): MAIN 94 at 127, mix 9, no position; it also starts the race's music and crowd (`0x28DC30`, `0x2A2E98` or `0x2A3128`…, `0x295678`).

- **Boost** (`0x298AB8(sound, rider, pressed)`, from `rider_boost` as a boost begins: held, meter left, no boost yet): the human rider only, no position, mix 9. First it cancels the timers of record `0x4A3040` (`0x2ADB08`; its callback `0x298AB0` just returns 1). The first boost of the race (`+0x59E4` = 0) starts MAIN 122, a loop (21,140–91,027 of 107,464 samples) kept at `+0x59E0`, which only the race's sound resets stop (`0x292870`, `0x286ED8`); `BoostPressed` (pad bit 16) adds MAIN 74; `+0x59E4` counts up. **Pressed with the meter empty** (`0x299090`): MAIN 108, the same way.
- **Trick level** (`0x299360`, from the rider's messages `0x117FE0` as the level timer `+0x2F0` starts): the human rider, before the finish (`Rider+0x470` < 0): a timer (`0x2AD9C8`) plays MAIN 107 at 127, mix 9, 400 later (ms, taken); an announcer line by the level (`arcade_level_line`, `0x2A3928`, event `0x20A8` with 16 at level 10, 4 below 5, else 8; corrected 2026-10-06: not a crowd cue, see *Speech*); the `0x4A3040` timers cancelled, and with no boost yet this race one set for 3000 (it does nothing when it fires).

- **Crash impact** (`0x296038`, from `rider_crash` at `0x10EBB8` as a crash starts, and from `crash_phase_air` at every hit, whether the rider then lies still or tumbles on): an AI rider's only within 100 m; volume by curve `0x482710` of `Rider+0x770` (127 throughout); on surfaces 2 and 3 LAND 9, elsewhere MAIN 48 + (r & 0x7FFF) × 3 / 0x7FFF with r from the sound object's generator (`0x2ADC88`); mix 5, at `Rider+0x110`, no distances.
- **Tumble loops** (`0x296590`, `0x296BA8(sound, crash)`): as phase 2 begins, at the end of the crash anim on the ground (`crash_phase_anim`) or an air tumble's touchdown: by the tumble's category (`0x311810` on layer 2), sliding (0x1D) or boardless (0x19) MAIN 51 (a loop, 1,848–30,911), rolling (0x1C) MAIN 52 (a loop, 0–76,775); an AI rider's within 100 m; 127, mix 5, at the rider, a callback record that does nothing (`0x4A3048`, `0x4A3050`: for the stop-all); the voice at `Rider+0x774` / `+0x778`, none started while one is held. Every exit from phase 2 (`crash_phase_ground` at `0x12D484`: reset, lie still, get up, back to the air) stops both (`0x296B48`, `0x297160`; `0x2AD318` with 0.75 in f12, a fade), as do the reset to the course (`0x299F48`), two script natives (`0x29D408`, `0x29D8D8`) and the race's sound resets.
- **Recover taps** (`0x29E2B8(meter, sound, rider)`, from `state_crash` when a press leaves the meter below 1): the human rider; MAIN 95 at 127, mix 9, no position, the record's pitch (`+0xC`) 0x1000 + (int)(min(meter, last) × 5) × 0x50, then last = meter (per player at `+0x6080`, cleared as the crash starts by `0x29E2A0` from `0x12CA68`). **Recovered** (`0x29E698`, a press that fills the meter): MAIN 96 at 127, mix 9, once (only if last ≠ 1; then last = 1).
- **Got up** (`crash_phase_get_up` at `0x12D8C0`, at the get-up's end): the landing sound with 0 as its float (the crowd cue for ≤ 0), at the last impact's volume.

- **Rider effects** (`0x29CC00(sound, kind, rider, amount)`): with a rider, the human one only; no position, mix 9, the default volume; kind 0 (`rider_speed_boost`, the speed boost pads) MAIN 112, 1 (`rider_trick_boost`) 113, 2 (`0x10E830`, a trick multiplier's meter gain) 117, with an announcer line at amounts 2, 3, 5, 10 (`arcade_effect_line`, `0x2A3BE0`, event `0x2145` with 1, 2, 4, 8; corrected 2026-10-06, was called a crowd cue), 3 (`0x10E8B8`) 118, else 116 (kind 4, from `0x2308E8` and `0x244AC4`, no rider).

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
- **Ambient emitters** (`sound_emitter_update`, `0x2A4BB0`, from `0x2A6A70`; the manager at `[gp+0x620]`): weighted points blended into up to three voices; the banks of birds, animals and machines in `AUDIO.BIG`. Not read further. Correction (2026-10-06): the manager at `[gp+0x620]` is the crowd (built from `crowd.inf` by `crowd_create`, ticked by `crowd_tick` `0x2A6A40` = the `0x2A6A70` above), its 400-byte instances are what `sound_emitter_update` steps; the birds/animals/machines reading is to be rechecked against that (see *The crowd*).

## The audio frame

`audio_tick` (`0x285920`) runs **once per drawn frame**, from the GameModule's draw (`0x22AFF8`) and the front end's (`0x1A2240`, `0x22C820`), not per logic tick. Every timing below that counts frames (fades as rate × 1/60, the speech list's 180, the intensity ramp) therefore stretches when the game drops frames. In order:

1. **Thunder**: when a lightning flash starts (`0x390A48`, true once per flash; [scripts.md](scripts.md), native 92), `sound_thunder` (`0x291160`) plays bank 8 slot 16, mix 5, no position (voice at `+0x5FCC`; the last one is stopped first if it still plays).
2. `audio_tick_systems` (`0x2AB680`): the bank monitor (`0x28A820`), the crowd (`crowd_tick`), the voice manager's tick (its vtable `+0x2C`, `voice_manager_tick`), the music (`0x2B40B0` on `+0x118`), the speech (`speech_tick` on `+0x5560`), the streams (`0x2AA950`).
3. **The duck's release**: while a duck is on (`+0x63D4` ≠ 3), once the speech stream has been seen playing (`+0x63E0`) its end restores all faders to 1.0 over 0.5 s (`mix_duck(0.5, 1.0, sound, 3)`).
4. `mix_fade_tick`, `mix_option_ramp_tick` (below).
5. With a GameModule: `music_air_tick`; then in audio state 6 (`+0x6474`, set by `audio_race_start_sounds`; `audio_set_state` `0x285908`): `music_intensity_tick` (unless paused, `+0x5FB4`), `sound_queue_tick`, the takeoff retries, the world sound slots (`0x297CC8`), `music_request_tick`, `zone_sound_tick`, `meter_sounds_tick`, `trick_level_max_tick`, `time_warning_tick`, `zone_loop_keep`, and `audio_resume` once the pause flag is set but the game's pause bit (`gp−0x6A0` bit 1) is clear.
6. `music_envelope_tick` (`0x2893B0`): a byte table at `+0x6868` (count `+0x6C50`, written in the render area by `0x375580`) stepped two frames at a time into the music's fader; only in mode 2 of `0x29EDB0` do bytes ≥ 30 mute it. Skim.

## Categories and the mix

Eleven categories at the sound object's `+0x62BC` + 16 × cat: `+0` the level set (0–1), `+4` × the category's trim, `+8` × its fader (`+0x6394` + 4 × cat), `+0xC` × its option ramp (`+0x63E4` + 4 × cat). `+0xC` is the scalar `sound_mix_scalar` hands to a voice. `sound_set_category_level` (`0x287428`) recomputes one (the level clamped to 0–1 first); category 0 also sends ×127 to the driver as the master volume (`0x3B7CB0`), category 4 also its ten sub-scalars (`+0x636C`…, × `gp+0x454`…`+0x478`, the sub-index being a character slot), category 1 also the song.

**The levels a race starts with** (read 2026-10-08): the constructor (`0x284990`) sets the master (category 0) to 10/11 (`0x49E408`, 0.90909094), clears `+0x6470` and applies preset 0 (`sound_set_preset`, every level 10/11); the options' defaults (`0x14F458`: the options word's low half 0x0AAA and bits 16–18 set, so music, speech and effects at 10 of 11, stereo, arcade and DJ on) then give every slider's categories 10/11 again. So in a race every category's level is 10/11, the driver's master 115 of 127, and a scalar is 10/11 × the race's trim (fader and ramp 1 until a fade or mix moves them).

**What they are**, from who uses them: 0 master; 1 music; 2 DJ; 3 PA (stadium announcer); 4 character speech (rider lines, grunts, anim-marker sounds); 5 effects (collisions, crashes, world sounds, wind, thunder, countdown, the pause click); 6 board (the loops, takeoff, landing); 7 not seen used; 8 ambient music (the peaks' ambient songs); 9 arcade effects (boost, trick level, meters); 10 arcade speech (the announcer). A speech stream picks its own by its sample's name (`speech_category_by_name`, `0x29EC08`): `DJ_` 2 (11 in the front end, whose scalar is `+0x5730`), `PA_` 3, `Arcade` 10, anything else 4. `mix.inf`'s nine names (MUSIC, DJ, PA, CHARACTER, BOARD, COLLISION, AMBIENT, ARCADESFX, ARCADESPEECH) don't map one to one onto these.

**Trims** (`sound_set_trims`, `0x288A40`): set 1, in a race (from the world banks' load `0x285FD0`): cat 1 1.0, 2 0.55, 3 0.43, 4 0.8, 5 0.8, 6 0.75, 7 0.8, 8 0.5, 9 0.75, 10 0.75; cat 4's sub-scalars 0.9, 0.9, 0.9, 0.9, 0.8, 0.85, 0.9, 1, 1, 0.95. Set 0, the front end: all 1, except cat 4 at 0.6.

**The options**: the sliders run 0–11 (`options_volume_to_level`, × 1/11, clamped; read back × 11 by `0x287398`–`0x2873F8`). Music (`options_set_music_volume`) sets cats 1 and 8, and 2 while the DJ is on and the radio mode isn't 2; effects (`options_set_sfx_volume`) 5, 3, 6, 7, and 9, 10 while arcade is on; speech (`options_set_speech_volume`) 4. The DJ switch (`options_set_dj`, `+0x62B8`) sets cat 2 to the music level or 0 (always 0 in radio modes 2 and 3); the arcade switch (`options_set_arcade`, `+0x62B4`) sets 9 and 10 to the effects level or 0. Presets (`sound_set_preset`, `+0x6470`, 0–5; callers not read) set every level to 10/11 or 0: 0 all; 1 without 2, 3, 4, 9, 10; 2 without 1; 3 without 1, 2, 3, 4, 9, 10; 4 only 1; 5 none.

**Fades** (`mix_fade`, `0x287738(level, time, sound, mask)`): the mask's bits name categories (1 → 1, 2 → 5, 4 → 4, 8 → 2, 0x10 → 8, 0x20 → 6, 0x40 → 7, 0x80 → 3, 0x100 → 9, 0x200 → 10). With time 0 their faders are set at once; otherwise one shared value (`+0x63D0`) moves toward the level by (level − now) / time / 60 each audio frame and is copied into all of them (`mix_fade_tick`). The option ramps (`mix_option_ramp_tick`) move each category's `+0x63E4` toward its target (`+0x6440`) by a per-category step.

**The duck** (`mix_duck`, `0x287C28(time, level, sound, mix)`): mix 0 is the mask 0x173 (`mix_duck_mask`): cats 1, 5, 6, 7, 8, 9, everything but the voices. A DJ line (its stream asking for cat 2, `speech_mix_scalar` `0x29ED28`) ducks them to 0.65 over 1.0 s; mix 3 restores 1.0 over 0.5 s (at the speech's end, above, and at the race's enter, its sound reset and the front end's enter).

`mix.inf` is parsed (`mix_load_config`, `0x287CF0`) into up to 25 mixes at `+0x647C` (0x28 bytes: the nine levels, then TIME in ms × 0.001). The duck's 0.65 and 1 s are constants in `.sdata`, but the mixes are used: **the WorldPainter's Mix layer picks one** (corrected 2026-10-06; the first pass found no reader). `music_zone_mix` (`0x2899C0`, from `music_zone_rider_tick` for the focused rider only, `sound_focus_rider(−1)`) hands the record's index to `mix_apply` (`0x2880D8`): when it differs from the current (`+0x646C`; negative counts as 0), the nine levels go to categories 1, 2, 3, 4, 6, 7, 8, 9, 10 in `mix.inf`'s order (MUSIC, DJ, PA, CHARACTER, BOARD, COLLISION, AMBIENT, ARCADESFX, ARCADESPEECH; category 5 is not mixed), each as level × 0.01, a level of −1 keeping the current or pending target (`mix_level`, `0x288098`). With TIME 0 the option ramps (`+0x63E4`) are set at once and the categories' scalars rebuilt (`+0x62C8` = `+0x62C4` × the ramp, and category 4's ten sub-scalars); otherwise each category's target (`+0x6440`) and step ((target − now) / TIME / 60 per audio frame, `mix_ramp_start` `0x2884D0`; none for a −1 level) are set and `+0x6410` turns the ramps on (`mix_option_ramp_tick`). On the disc: mix 0 everything at 100, mix 1 everything but MUSIC and AMBIENT at 70, mix 2 MUSIC 70, DJ and PA 50, the arcade pair 70; all with TIME 3000.

## Music

**The player** is at the sound object's `+0x118` (its first word the sound manager), with a listener interface at `+0x5558` (vtable `0x482FF8`, `this` − 0x118): `+0x14` `music_play_named(name, 0xC, mix scalar, flag)` (`0x28F1A0`: starts the song, and while the music is audible shows the HUD element `hud`), `+0x1C` `music_event(n)` (`0x28F050`), `+0x24` `music_cue(n)` (`0x28F0F0` → `music_cue_once`, sent only when it differs from the last, `+0x41C`).

**Songs** (`music_load_config`, `0x2B25E8`, from `music.inf`, at most 64): a name at `+0x124` + 11 × i and a 0xAC-byte config each (`cSongConfiguration`): `+0x00` PATHDATA, `+0x20` MUSDATA, `+0x40`/`+0x44` the LOOPDATA count and names, `+0x64` BeatsPerMeasure, `+0x68` MeasuresPerBar, `+0x6C` PhrasesPerBank, `+0x70` BeatsPerPhrase, `+0x74` PhraseAlign, `+0x78` DelayCount, `+0x7C` DelayFeedback, `+0x80` DelayTime, `+0x84` DelayLevel, `+0x88` Pathlevel, `+0x8C` Asynclevel, `+0x90` BPM (float), `+0x94` DUCKTOLOOPS, `+0x98` SEDVALUE, `+0x9C` LOWPASS, `+0xA0` PREVIEW, `+0xA4` SONGBIG; per song five CATEGORY flags (`+0x420` + 20 × i) and TITLE, ARTIST, ALBUM (`+0x934`, `+0x2234`, `+0x3B34` + 100 × i, `music_song_title`/`artist`/`album`). `+0x3E4` the count, `+0x3EC` how many have ADDTOFE.

**A playing song** (`song_create`, `0x2B1978`; `+0x408`): its PATH data from `audio/music.big` (SONGBIG 1) or `music2.big`; its volume the frame's × Pathlevel / 100. `song_tick` (`0x2B1F08`), once the data is in, opens PATH's main stream (MUSDATA, id 0x11000001, a 0x37000-byte buffer) and, with LOOPDATA, the loop stream (id 0x11000002), then sends any cue that came early (`+0x30`). Each tick after: the low-pass from LOWPASS (`song_set_lowpass`), and the main volume = the song's level byte `+0x40` (0–127) × 0.01 × Pathlevel × the mix scalar × cat 1's trim, sent to the stream's voice, unless it is fading (`+0x48`, `song_fade_out`: the voice faded to 0 over the given seconds) or `+0x54` is clear (the ambient songs). `+0x58` a tag: 1–3 the peak hubs, 0x65–0x67 the peak ambients, 0x12D `charsel`, 0x191 `pktrans` (`music_set_tag`, `music_get_tag`). `music_stop` (`0x2B37E8`) cancels the music timers, frees its banks and ends the song.

**PATH** (EA's interactive music; read 2026-10-06, its own section below): the game calls `path_load_map` (`0x3D1EA0`, the `.mpf`), `path_stream_open` (`0x3D2140`), `path_post_event(−1, n)` (`0x3D1240`: `song_event`, ignored while `+0x5C` locks it unless forced; **a cue is an event of the song's map**), `path_set_control(0x11000001, v)` (`0x3D08C0`, 0–127: the value the map's branches choose by; `song_set_intensity`), `path_set_master(0x11000002, v)` (`0x3D5058`, 0–100: `song_set_volume`, the loops' master volume), `path_status` (`0x3D0D08`; `song_path_status` −1 = not playing), `path_stream_bank` (`0x3D2948`), `0x3D2BA8`, `path_pause` (`0x3D0B88`). "Intensity" was a guess from the use and holds: the maps' branches pick calmer or busier segments by it.

**The playlist**: `playlist_load` (`0x289248`) reads a `playlist.inf` section (`SSX Mix`) into a 64-bit mask (`+0x3F8`; its copy at `+0x400` is the full list); the profile's own list replaces it in radio modes 1 and 3 (`music_set_custom_playlist`, `+0x6098`, `playlist_set_mask`). `playlist_next` (`0x2B3FE0`) moves the current index (`+0x3F0`) to the next song in the mask, wrapping; given a category that has songs in the list, to the next of that category. There is no shuffle (`0x2B3D88` is empty).

**The race's song** (`music_pick_race_song`, `0x28D1B0`): the index = r × (the ADDTOFE count) / 0x7FFF, then 1 to 11 steps (r × 10 / 0x7FFF + 1) of `playlist_next` by the event's category (`music_event_category`: race 0, slopestyle 1, big air 2, superpipe 3, else 4; game mode bytes `[0x535612]` 6–8 give 0, 9–11 give 1); landing on the last race's song (`+0x62A4`) costs one more step, then one ignoring the category. r is the sound object's generator (`0x2ADC88`).

**Events** (`newrace_event_record`, `0x144BC0`: `0x43D550` + 100 × `[0x535608]`; its first word the kind): 0–4 race, 5–7 slopestyle, 8–10 big air, 11–13 superpipe, 14–16 another kind, 17+ free riding. The peak (`event_peak`, table `0x482980`, as 1, 2, 4): kinds 0, 1 → 1; 2, 3 → 2; 4 → 3; then 1, 2, 3 for each three from 5 to 16; 17, 18 → 1; 19, 20 → 2; 21 → 3.

**Starting it** (`music_start_race`, `0x28CCC0(sound, cue, keep, peak, flag)`): nothing while `sound_game_blocked` (`0x288808`: the GameModule's `+0x28` record, the `Replay` ([gameflow.md](gameflow.md)), in state 1–9: a replay plays; so "blocked" means "in a replay" throughout this doc) unless `+0x6294`. In radio mode 2: `Peak1Amb`/`Peak2Amb`/`Peak3Amb` by the peak, at mix 8, tag 0x65–0x67, no tick volume, intensity 127. Otherwise an event of kind 17 or more (not in game modes 6–11, keep and flag clear) gets its peak's hub song (`Peak1`/`2`/`3`, mix 1, tag 1–3, cue 12, intensity 127); all others the playlist's current song at mix 1 (remembered as the last, its SEDVALUE at `+0x5778`), cue = the given one (0x24 when flag and kind > 16), and the intensity ramp restarts.

**The intensity ramp** (`music_intensity_tick`, `0x28ED28`): for a hub song (tag 1–3) 127; otherwise a frame counter, restarted by `music_intensity_restart` (`0x28EE30`) at every race music start, every crash (`crowd_crash_reaction`) and every reset to the course (`0x299F48`), climbs to N = 800, 1000 or 1200 frames by the focused rider's average stat level (`sound_rider_level_class`: < 4, < 8, else); count / N × 127 goes to the main stream (`0x3D08C0`). So 13 to 20 s at 60 fps after each start or fall.

**Big air** (`music_air_tick`, `0x28C5F0`): the focused rider in the air (physics mode 1) with the landing predictor's answer (state 1 or 3); T, the predicted air time (`+0x98`), is latched on the first frame. While T > 2 s and not blocked: elapsed = max(the predictor's `+0xA0`, the last); D = the starting elapsed + max((`+0x9C` − `+0xA0`) / 2, 0.5), fixed at the start; f = clamp((1 − T × 0.4213) × 127, 20, 127), so 20 for any T over 1.9 s; h = clamp(127 − (127 − f) × elapsed / D, f, 127). The wind (`sound_wind_start`, MAIN 32, mix 5, no position) plays at (127 − h) / 127 × cat 5's scalar (its own scalar `+0x5830`, `+0x5834` started). When the song allows it (T > 4.0 s, DUCKTOLOOPS set (`music_ducks_to_loops`), not a big-air event or game mode 2, not `0x2A3F00`, no section active): the song's level byte = h (the main stream fades to 20/127 by D) and the loop stream's level = (147 − g) / 127 × the music scalar with g = clamp(127 − elapsed / D × 107, 20, 127) (the loops come up from 20/127 to full); on the first frame PATH gets event 7. Back on the ground (or T ≤ 2 s, or blocked): the wind stops (`sound_wind_stop`), event 8 if the song's flag `+0x4C` is set and cues are allowed, the level byte back to 127 and the loops to the music scalar.

**Zones** (`music_zone_rider_tick`, `0x2895D0`, from the rider's phase 10 for a local rider in view 0 or 1): the rider's position is looked up in WorldPainter layers bound at the race's enter (by names at runtime strings `gp+0x21F8`, `+0x2200`, `+0x2208`): `+0x625C` + 4 × view → `music_zone`; `+0x6C80` → `music_zone_mix` (`0x2899C0`, the mix, above); `+0x5FA0` → `music_zone_ambience` (`0x289720`), only in radio mode 2 (`music_ambient_mode`, `0x289710`). Both act for the focused rider only (`sound_focus_rider(−1)`). The "Ambience" layer is the ambient music's map, not the trigger ambiences: value −1 nothing, 31 the Peak 1 ambient song (`music_start_race` with peak 1) unless tag 0x65 plays, 32 Peak 2's unless 0x66, 33 nothing, any other value a cue to the playing song (the disc's 26 and 28 are cues). `music_zone` (`0x28D6B0`) by the region's kind A and value B:
- A = 0, for the focused rider: B is a cue. 0: cue 0 (or the race music started if none plays). 11 (outside game modes 6–11): when armed (`+0x6270`) and new (`music_cue_changed`, `+0x629C`): cue 11, a 2 s `music_change_timer`, then, unless the region is the last one, a 1.5 s DJ timer (kind 0 or 1 by `+0x5790`); disarm. 13 when new: cue 13 and a DJ flag (`+0x5750`) for a new region. 14–17 when new in a new region: DJ flags (`+0x5758`, `+0x5740`, the value at `+0x575C`). 18 (in mode `0x2A3D68`) and 11 in modes 6–11: when armed and new in a new region, `music_change_song`. 42: event 42 in a new region. Anything else: cue B.
- A = 1 / 2: a section's entry and exit (`music_section_enter`/`exit`): cue n starts it, n + 1 ends it; one owner at a time (`+0x62A0`, the player index of the focused rider that entered first); `+0x623C` the active section (it also blocks the big-air effect). A = −1 releases (`music_section_release`).
- The region is remembered (`+0x6264`, `+0x6268`).

**Changing song** (`music_change_song`, `0x28DC40`): unless channel 0's line belongs to speaker 10 (`speech_is_riders(10)`: the voice's `+0x80`; 10 is not a rider pointer, probably the DJ's id; then a retry in 100 ms, `music_change_retry`): a 2 s fade-out when the DJ is off, cue 18, the next race song picked, a 2 s `music_change_timer` (`0x28DDB0`: once PATH reports the old song stopped, it posts a request), and a 1.5 s DJ timer of kind 3 with the new song's SEDVALUE (the announcement). `music_next_song` (`0x28F808`, from the overlay at `0x208C70`) does the same at once when a hub song, `pktrans` or nothing plays.

**Requests** (`music_request_tick`, `0x28DE28`, a pending `+0x6274` of kind `+0x6278`): 0 the peak's hub song (of the current event, or of `+0x6284` unless it is the marker 0x17), cue 12, intensity 127; 2 the same when `0x2A3D58` says no (its second argument isn't resolved), else a new race song with cue 0x24 (nothing when `+0x6284` is already 0x17; then 0x17); 3 the race music with cue 0x24; 4 and the rest the race music with cue 0.

**Game events** (`music_game_event`, `0x28E5E8(sound, kind, flag)`, from `0x27A588`, which gameflow's `0x235978` and `0x2362F0` call): 19 (with flag, once `+0x627C`): an event's end: DJ lines (`dj_line_20e5` and a flag), song announcement timers, or by the peak a 2 s fade with a cue 11 / song change; 20 (with flag): back to the mountain: DJ flags, timers, the zone loop, the tumble and trick loops cleared; in events of kinds 14–16 the first time (`+0x579C` + 4 × kind), `pktrans` (tag 0x191, cue 2 or 3 by the peak, intensity 127, paused), else a new race song after 10 ms; the DJ's welcome (`dj_line_20e5(0, 1)`) when `0x2A4440`. 21–25: a new song after a 1 s fade (3 s timer). Others: cue = kind.

**Radio modes** (`music_set_radio_mode`, `0x28BCA0`, `+0x608C`): 0 the full list and the profile's DJ switch (bit 17 of the word at `0x535010`); 1 and 3 the profile's list (3 without the DJ); 2 no songs: the peaks' ambient tracks, DJ off. A change during a race restarts the race music when the current track no longer fits.

**Pause**: when the pause overlay opens the GameModule's tick calls `audio_pause` (`0x289898`: every voice paused (`voices_pause_all`), the song paused (`music_pause` → `0x2B1D40`)) and `sound_pause_click` (MAIN 0 at mix 5, `sound_play_simple`). `audio_resume` (`0x2898E0`), on the first audio frame after, resumes both and stops speech channel 0 if a line was cut (`+0x5828`). The countdown pauses the song (`sound_countdown`, at count 3 or 1) and Go resumes it (`sound_go`).

**The front end** (`audio_fe_enter`, `0x285CD8`): trims set 0, audio state 1, bank 0 from `[FE]`, the `charsel` song (tag 0x12D); `fe_music_screen` (`0x28EE68`) sends a screen's number as the cue when the screen changes (0 → 9 once a cue has been sent, 2 and 9 → 2, 1–8 themselves). `audio_fe_leave` (`0x285F28`) stops the song (or fades it over 1 s), clears the timers and voices and unloads bank 0. `fe_music_stop`, `fe_music_restart` (the charsel song again, with the last screen cue).

**More music hooks** (2026-10-06):
- **The start side** (`music_start_side`, `0x28CA70`, from `gamestate_start_side_tick`): `pktrans` at mix 1, tag 0x191, cue 1, intensity 127.
- **The finish camera** (`music_finish_cam`, `0x28CB20`, from `gamestate_finishcam_enter`): not blocked, not radio mode 2, the GameModule's `+0xC0` record in state 3 and `[0x536130]` < 3: the song `chartune`, tag 0xC9, intensity 127, `0x2B4730(1)`, and a cue chosen by the record's word 6 + `[0x536108]` (0–9, probably the rider's character): 0 → 10, 1 → 2, 2 → 8, 3 → 1, 4 → 5, 5 → 9, 6 → 3, 7 → 7, 8 → 4, 9 → 6. `chartune.mpf` holds ten segments, one theme per rider. The song playing before is remembered (`+0x62AC` ← `+0x508`) and restored by `music_replay_start`.
- **A rider's finish** (`audio_rider_finish`, `0x286BC8`, from `rider_finish`, for the focused rider of its view only): crowd cheer level 2, the tumble and trick loops stopped; when cues are allowed, cue 0x24 (game mode `[0x535610]` 2 or 3 with the record's word 0 below its word 0x1C, also clearing `+0x627C`) or else cue 10; then the PA's finish line (`0x2A3430`) or `pa_rider_line`, and the DJ's (`0x2A42E8`) outside split screen.
- **A challenge's end** (`music_challenge_end`, `0x29D408`, from `challenge_end` and `wscript_mission_query`): the tumble and trick loops stop; event 8 if the song's air flag is set (the loops out, below); unless radio mode 2: on a hub song (tag 1–3) the three music timers are cancelled and a race song started; otherwise the backend's result (`0x154810`, interface 10; kept at `+0x5FD0`) sends cue 0x21 (1), 0x22 (2) or 0x26 (3), none for 0 and 4. In `go.mpf` events 33, 34 and 38 stop the main stream at once, start the loops' node 537 and after 1.2 s jump the main stream to a stinger: success and failure.
- **Overlay music** (`music_overlay_start`, `0x28F2E0`, from the overlay at `0x200B08`): unless paused, when `0x28AED8` allows: every voice paused (remembered at `+0x6088`) unless `+0x5818`, front-end sound 9 (`fe_sound`, `0x294CA0`), and outside radio mode 2 the song faded out over 1 s, a music-category sound started (`music_overlay_sound`, `0x28F490`: volume 127, category 1's scalar; voice `+0x62A8`), cue 0, intensity 127. `music_overlay_stop` (`0x28F3A0`) resumes the voices, stops that sound with a 1 s fade (`0x28F7C0`) and, when asked and `0x2A3CB8` allows, restarts the race music.
- **Other starts**: `music_replay_start` (`0x28EF28`, from `game_start_replay`): with no song, or `chartune` playing (whose remembered song comes back), a request of kind 3 after 10 ms and `+0x6294` set (music allowed while blocked); else `+0x6298`. `music_set_next_event` (`0x28F280`, from `0x2018F0`) stores an event kind (`+0x6284`) and, when it is the current event's, `music_request_new_song` (`0x28ECB8`: the zone state and cue memory cleared, a race song picked, request kind 2 after 10 ms). `music_peak_check` (`0x28D2C8`, from `music_game_event`): unless `+0x6284` is 0x17, restarts the race music when the tag isn't the event's peak's ambient tag. `music_session_start` (`0x286FD0`, from `0x1FD160` and `0x1FDBD0`): in game modes `[0x535610]` 5–6 a race song (or cue 0 to the one playing) and, with nothing in the category-0 queue, the DJ's first line in split screen or its flag.

## PATH: EA's interactive music (`0x3CF780`–`0x3D5FE0`)

EA's PATH library ("V4.04.10", Bjaques, September 2003) plays a song as a graph of short segments. It reads the song's map (`.mpf`), streams the segments from the song's data file (`.mus`) back to back, picks each next segment from the current one's branches by a control value the game sets, and runs events (the game's cues) that jump, stop, wait and fade. Below it sits a thin platform layer in the game's own code, `pathxSND` (`0x2ADCF0`–`0x2AF5D0`), that drives EA's sound driver. Read in full 2026-10-06 except where noted; the port needs all of it that the disc's maps use (*On the disc*, below).

**Clock and service.** PATH's time is milliseconds from the 60 Hz timer (`pathx_time_ms`, `0x2AF098`: the count × 1000 / 60, so it moves in 16.7 ms steps). Opening the first stream calls `pathx_init` (`0x2ADD70`), which registers two callbacks that both run `path_service` (`0x3D4C78`): `0x3D5018` (argument 0x20) on EA's periodic list (`0x3E53E0`: every 5 timer ticks, 12 a second, run from the main loop's yield `0x3E5510`), and `0x3D5038` (0x42) on the sound driver's tick list (`0x3B5460`; the driver's thread `0x3C14F8` runs its tick `0x3B5140` 100 times a second, `0x3B5090` turning its 94 passes a second into 100 ticks). A global lock (`0x44F030`) makes every entry point refuse (−18) while another runs. `path_service` does nothing while paused (`0x44F02D`, `path_pause(−1, …)`); otherwise it snapshots the platform streams (`pathx_refresh(0)`: for each queued segment, its time left from the driver's play position) and, for each of the four instances, finds the leader (`path_find_leader`, `0x3D4650`: the playing stream with the longest lookahead; the instance's `+0`, `+4` and `+8` its slot, lookahead and part's section) and services it (`path_instance_service`, `0x3D4A60`).

**`path_instance_service`.** The lead is the instance's `+0x10` (10 ms) in the driver's pass and `+0x0C` (50 ms) in the main one. The main pass first and last runs the events (`path_events_tick`) until a pass runs nothing. For each of the 24 stream slots that is open, not paused and has a part: the three ramps step (volume, `path_volume_ramp_tick`; channel level `0x3D5810`; effect send `0x3D5A38`, each when its curve byte is set). Low-latency streams (lookahead below 50 ms) are serviced in the driver's pass, the others in the main pass: with no start pending (`+0x4C`) and the platform stream wanting data (`0x2AE8F8`), the next segment is scheduled (`path_schedule_next`) once the queued time left (`path_time_queued`, `0x3D44A0`) is at most the lookahead, or, for a stream waiting on a sync time (`+0x48`), once now + lookahead + lead reaches it. A pending start fires (`0x2AE720`, the platform stream played) once it is within half the lead.

**Instances** (`0x517010` + 0x928 × i, four; `path_load_map` `0x3D1EA0` takes the first free one, checks `xDFP` and version byte 4, and returns the map's byte `0x0C`): `+0x30` the id (0x10000000 << n | 0x01000000 << byte `0x0C`, n counting earlier maps with the same byte: the first map is 0x11000000), `+0x34` the map, `+0x38`–`+0x54` its tables (below), `+0x58` + 4 × slot the streams (24), `+0xBC` sixteen s16 registers, `+0xDC` the active events (16 pointers; count `+0x91C`) whose copies live in a 0x800-byte pool at `+0x11C`; `+0x0C` 50 and `+0x10` 10 (the leads), `+0x14`/`+0x18`, `+0x1C`/`+0x20`, `+0x24`/`+0x28` the three ramps' time (ms, default 1000) and curve (default 1), `+0x2C` the first control value (0). A stream's id is the instance's bits | 1 << slot.

**Streams** (`path_stream_open(id, file, lookahead, …, queue size, …, buffer, size)`: a 0x110-byte record plus 16 bytes per queue entry, in the caller's buffer; the platform stream from `0x2AE1E8`): `+0x00` the slot, `+0x01` the control value (`path_set_control` keeps the old one at `+0x02`), `+0x03` paused, `+0x04` the master volume (0–100; new streams take `0x44F02E`, 100, or what `path_set_master(−1, …)` set), `+0x08` the ramp's start time, `+0x0C`/`+0x0D`/`+0x0E` the volume ramp's start, curve and target (`+0x14`…, `+0x1C`… the other two), `+0x20` bits 0–3 the loop counter, 4–8 the beat counter (signed; −1 none), 14–18 the queue size, 19–23 the queue's write index; `+0x24` the lookahead (ms; `path_set_lookahead` `0x3D1118`), `+0x2C` the loop node, `+0x2F` low-latency, `+0x30` the current part node, `+0x34` the level (0–127, starts 127; −1 after a fade ends), `+0x36` the current node, `+0x40`/`+0x44` the segment's length and its beat's, `+0x48` the sync time, `+0x4C` a pending start, `+0x54` the platform stream, `+0x58` the last queue id, `+0x5C` the file's path, `+0xFC` the queue (node, length, beat counter, id per entry), `+0x100` the state (`path_stream_state`). **The game opens two** (`song_tick`): slot 0, the main stream (MUSDATA, lookahead 500 ms, two queue entries, 0x37000 bytes), and slot 1, the loops (LOOPDATA, a bank of short samples; lookahead 10 ms, so low-latency and beat-synced to the main stream, one entry).

**The map**: nodes, events, routers, tracks and the sample table (layout below, to move to [ea-audio.md](../formats/ea-audio.md)). A node's kind (its first s16) says what it is: above 0 a **segment** (sample-table entry kind − 1); 0 a **part**, heading a section; −1 a **loop node**; −2 a random pick; −3 posts an event. Each node has its stream slot, its section, and up to 31 **branches** (min, max, target node).

**The `.mpf` layout** is in [docs/formats/ea-audio.md](../formats/ea-audio.md), *The map's layout*.

- **A node**: word 0 = s16 kind, bits 16–20 the stream slot, 21–26 the section, 28–31 a signed loop count (loop nodes: 0, 15 = forever, 6, 12, 13 on the disc); word 1 = byte 0 the router (0 none), byte 1 (0x10 on the disc), bits 12–16 the branch count, 17–19 1 = random choice (parts), 20–23 bars, 24–27 beats per bar (segments: 1 and 4, once 2 and 4); word 2 = bits 8–9 the sync mode, 10–14 an auto-fade (parts; it would post a made-up fade event, 0 on the disc), 20–31 the index of the segment's part node (for a part, its id); word 3 = bit 1 replay per beat, bits 2–13 (−3 nodes) the event. Then the branches, 4 bytes each: s8 min, s8 max, s16 target node. Size 16 + 4 × branches.
- **The events** (`+0x40`): after the last node (its offset + 16 + 4 × branches, rounded up to 4), u16 × events: each event's offset ×4. An event: four header words (in the file 0, 0, 0, then its index in the low 16 bits and the action count in bits 16–21; bits 22–27 the cursor and bit 29 disabled at run time), then 16 bytes per action: word 0 = the stream slots (bits 0–23) and the instance bits (24–31: 0xF1 or 0x1F on the disc), word 1 the deadline (0 on the disc), word 2 = byte 1 the type (*Actions*), word 3 the argument.
- **The routers** (`+0x48`): after the last event (rounded to 4), u32 × (routers + 1) offsets ×4; router r's entries lie between offsets r − 1 and r, each u32 = from node << 16 | to node. The last offset is where the track table starts.
- **The tracks** (`+0x4C`): u32 × (tracks + 1) offsets ×4 into one sample table (`+0x50`, right after); the tracks are consecutive ranges of it and the last offset is the file's end (`+0x54`). Segments index the table as a whole (kind − 1).
- **The sample table**: 8 bytes per segment: u32 the data's offset in 128-byte units in the `.mus` (bank streams: bank << 16 | first sample) and u32 the length in ms (e.g. `mapsel.mpf`: sixteen 1,920 ms segments, offsets 0, 0x616 … 0x5B4A; 0x5B4A × 128 + 0x616 × 128 is the 3,190,784-byte `mapsel.mus` less 2 KB of padding; 199,424 bytes per 1.92 s fits six channels of EA-XA at 32 kHz, as its WAVs have).

**Choosing the next segment** (`path_schedule_next`, `0x3D3870`, when the queue runs low; the stream is copied first and restored if queuing fails):
1. A segment being replayed beat by beat (a beat counter of 1 or more, the node's repeat flag, word 3 bit 1) stays on the same node until the counter passes beats × bars.
2. Otherwise `path_choose_branch` (`0x3D32F0`) picks a target from the current node by the stream's control value v: the **first** branch with min ≤ v ≤ max; with none, the branch whose min or max is nearest v (the first at the smallest distance; if every distance is 127 or more, the first branch); with no branches, −1 (stop). On the stream's loop node (`+0x2C`, set on entering a loop node whose count isn't 0; a count-0 loop node chooses by the control value like any node), v is the loop counter instead (its 4-bit signed value & 0x7F); a positive count on the node (word 0 bits 28–31) decrements it each pass and clears the loop node when it reaches −1, so a count of n plays the loop's branch n times and then the 0–0 branch; a count of 15 (−1) loops forever on v = 127.
3. `path_walk` (`0x3D3450`) follows non-segment nodes until it reaches a segment, choosing at each by its branches (first through `path_route`): a part sets the stream's part node (`+0x30`), calls the node callback (`0x44F024`, none here) and, with its random flag (word 1 bits 17–19 = 1), makes the next choice with v = (now / 23) & 0x7F; a loop node with a count sets `+0x2C` and the counter on first entry; −2 picks with that random v; −3 posts its event.
4. `path_route` (`0x3D37E0`): when the node leaving has a router (word 1's low byte r ≥ 1), each of router r's entries (u32: from << 16 | to) that names the target replaces it, in order. The disc has no routers.
5. If the segment belongs to another stream slot, that stream gets it instead (`path_hand_over`, `0x3D3BA0`: a made-up event that waits the leader's time left − 10 ms, then branches there) and this one stops. Otherwise `path_queue_segment`.

**Queuing** (`path_queue_segment`, `0x3D3CF8`): node −1 stops the stream (part, node and counter cleared). The volume is master × 0.01 × level (the stream's current one when that is negative). The sample-table entry gives the offset (128-byte units in the `.mus`; for a bank, the bank << 16 | the first sample) and the length in ms. A normal stream queues it behind what plays (`pathx_queue`, `0x2AE4D0`); with nothing queued it asks for an immediate start and sets the pending start to now. A low-latency stream with a leader that isn't itself, and whose part node has a sync mode (word 2 bits 8–9), plays per beat: its beat counter starts where the leader is (`path_sync_beat`, `0x3D31A8`: mode 0x100 the leader's next beat within the bar, (beat + 1) mod beats + 1; mode 0x200 so that it ends with the leader's segment; 0x300 from 1; 0 none), the sync time is set to the leader's next beat (`path_beat_info` `0x3D2E08`: beat = length / (beats × bars), the time to the next beat; less than half a beat away counts the beat after), and each beat queues one bank sample (first sample + counter − 1) at most every half beat (`0x44F39C`). The queue record keeps the node, length, counter and id.

**Events** (`path_post_event(id, n)`): n's low byte is the event (its bits 8–11 pick a map slot); an event at or past the map's count fails (−13), a disabled one (header bit 29) is ignored; otherwise it is copied into the pool (`path_event_copy`, `0x3D1BB8`, "PATHI_copyevent"; fails when the pool is full) and added to each matching instance's list (`path_event_add`, `0x3D1AD0`; at most 16) with its start and last-action times set to now. `path_events_tick` (`0x3D19D0`) runs each listed event (`path_event_run`, `0x3D1878`) and removes it (`path_event_remove`, `0x3D16F8`, compacting the pool) when its actions are done or its timeout (header `+4`, when set) has passed. An event runs from its cursor: an action whose deadline (word 1; relative values become now + value at first look) has passed is marked done and skipped; one already done is skipped; otherwise `path_action_run` (`0x3CF780`) runs it, for each stream its slot mask names, and returns whether it is done. A done action moves the cursor on and stamps the event's last-action time; one not done holds the event there until a later pass.

**Actions** (word 2's byte 1; the argument is word 3):
- **1, condition**: subject (word 2 bits 16–19) 0 true; 1 the stream's state (`path_stream_state` `0x3D0818`: 1 no stream, 2 idle, 3 a start pending, 4 its time reached, 5 near the segment's end (time left ≤ lookahead + 50 ms), 7 playing) equal to the argument (5 also matches 2; 6 turns the action into "until the node changes"); 2 the current node, the current part's id (word 2 >> 20) or section against the argument, by the comparison (bits 23–25: 1 =, 2 ≠, 3 >, 4 <, 5 ≥, 6 ≤); 3 the stream's level; 4 and 5 the platform's channel level and effect send. False: the actions after it, up to the next condition, are marked done. Bit 22 inverts. With an if/else mode (bits 20–21 = 1 or 2) the condition is done either way, and when true the actions from the matching else (a mode 2 or 3 condition at the same depth) to the next are skipped (`path_action_skip_else`, `0x3D06C8`); without one, a false condition holds the event.
- **2, wait**: done once now − the last action's time ≥ the argument (ms).
- **3, wait for the beat**: turns itself into a wait for the time to the next beat (argument bits 4–7 = 0), bar (1), the segment's end (2), or the segment's end after the part changes (3).
- **4, branch** (PATHACTION_BRANCHTO): target node = the argument's low s16, section its byte 2. A node of −16 to −31 reads register 0–15 (a section of −16 to −31 likewise), −33 is the current node; a section of −32 the leader's. With a section ≥ 0 the node is the n-th part (kind 0) of that section (n from 1; a missing one, and n = 0, give −1). A bad node prints the message (debug flag 0x20) and becomes −1. Unless bit 24 is set, a normal stream with a start pending makes the action wait until the start has fired. Bit 24 flushes the platform stream's queue first: the change is heard at once. Then `path_walk` from the target and `path_queue_segment`; on failure the stream and the event list are restored and the action retried.
- **5, pause** (argument bit 0), **6, volume fade** (target = byte 0, curve = bits 8–14, time = bits 16–31 ms, kept in the instance: a second fade changes the first's time), **7, channel level** (channel byte 0, level byte 1), **8, effect send**, **9, level** (byte 0; applied as level × master / 100), **10, set register** (register = byte 2 < 16, value the low s16; −33 the current node, −32 the leader's section), **11, fade the channel level**, **12, post event** (byte 0), **13–15, enable or disable an event** (byte 0, −1 all; flag byte 1), **16, fade the effect send**.

**Fades** (`path_volume_ramp_start` `0x3D5EC8`, `path_volume_ramp_tick` `0x3D55E8`): from the stream's current volume to the target over the instance's time; t = elapsed / time, u = t when falling, 1 − t when rising; curve 1 gives f = 1 − u, 2 f = 1 − u², 3 f = 1 / (25u), others none; the volume is min(start, target) + |target − start| × f, sent only while 0 ≤ f ≤ 1; at t ≥ 1 the target is set and the ramp cleared. So curve 1 is linear, 2 eases (fast then slow rising, slow then fast falling), 3 jumps a 25th of the way and then moves hyperbolically.

**The platform layer** (`pathxSND`; 24 streams at `0x4D3898`): `pathx_queue` sets the volume (when given) and either plays a bank sample (bank streams) or queues the `.mus` range on EA's stream (`0x3B7428`/`0x3B7960`), shifting the queue records; `pathx_refresh` (`0x2AECD0`) works out each queued part's time left from the driver; `pathx_time_left` (`0x2AE7D0`) reads it. The three controls: **volume** (`pathx_set_volume`, `0x2AF3E8`, through `0x3B79C0`), **channel level** (`pathx_set_channel_level`, `0x2AF208`: one channel's level, `+0x61` + channel on each driver voice: the six-channel segments' three stereo layers), **effect send** (`pathx_set_fx`, `0x2AF2A8`: the voice's `+0x5F`, its bit in the driver's effect mask). **`pathx_set_volume` does nothing unless the sound object's `+0x6280` is set**, which `music_start_race` sets only when it starts a peak's ambient song (radio mode 2) and clears at other race-music starts. So for every playlist song PATH's fades and levels are silent and the game drives the volume itself (`song_tick`, `song_fade_out`); only the ambient songs hear them.

**On the disc** (45 maps, `scratch` survey 2026-10-06): actions of types 2, 4, 6 and 10 only (1,494 branches, 466 register sets, 245 waits, 224 fades): no conditions, beat waits, levels, effect sends, posted events or deadlines; no routers, no −2 or −3 nodes, no part auto-fades. Branches either go to a node directly (section −1; 1,165) or are "section 0, node 0, now" (329): stop at once. Registers are only ever set to the current node (−33), so events save a place and a later event branches to −17 … −22 to come back. Waits are 3,100 ms (after a 3 s fade, then stop) and 1,200 ms (before a stinger) mostly; fades are almost all linear, 3 s, to 0 or 127. 13,620 segments, 925 parts, 926 loop nodes; main-stream segments have one to three branches by intensity, commonly 0–50 / 50–100 / 100–127, 0–100 / 100–127 or 0–50 / 50–127 (the first match wins at the shared bounds); slot-1 parts often pick at random (64) and sync to the beat in the bar (41); 809 of 881 slot-1 segments replay per beat. For example `go.mpf`: event 0 branches the main stream to node 3 and saves registers 1–5; 1 saves register 1 and jumps to node 383, 2 returns to register 1; 7 starts the loops (node 511) and 8 stops them at once (the big-air pair); 19 fades the main stream out over 3 s, waits 3.1 s and stops it; empty events are no-ops.

**What the port needs**: a PATH interpreter with millisecond time in 1/60 s steps; streams with a lookahead (500 ms main, 10 ms loops) that queue the next segment when the queued audio left falls to it; the branch choice (first match, else nearest bound) by the control value (`music_intensity_tick`'s 0–127), the loop counter or the random value (now / 23); parts, loop nodes, registers; events with the cursor and waits; the immediate flag (flush) versus queuing behind the playing segment; the loops' beat sync; fades (heard on the ambient songs only).

## Speech

**The engine** is EA's speech library (SED, `0x3D7xxx`, not read): a line is an event id, requested by `0x3D7B58(1, 0, id)` and the function at `gp+0x1754(handle, count, arguments…)`, the first argument usually the speaker's code (`0x29F058` for a rider: its character and variant through `0x29EFD8`) or the language. Before asking, the game checks its anti-repeat list (`speech_queue`, `0x2B1180`): ten 0x20-byte entries at speech `+0x18` (in use, life, channel, event, rider, priority…); a request matching a live entry is refused (or its life refreshed when asked), a new one lives 180 audio frames (`speech_queue_tick`). Priorities passed: 10 the DJ, 11 the PA, 12 the announcer.

**Channels** (`speech_tick`, `0x2B09A0`, two at speech `+4`): `speech_channel_tick` asks the speech interface's `+0x24` (`dj_next_line`) for the next DJ line whenever a channel is idle (`speech_channel_idle`: its stream stopped, or less than 500 left), then polls the library (`0x3D7B90`, `0x3D7A18`). Rider lines need channel 0 free (`speech_channel_free`). A line's stream starts through the interface's `+0x0C` (`speech_play_stream`, `0x285220`): falloff 100 m (30 for a local speaker, or as given), at the speaker's position, voice priority 3, volume 127. The interface is the vtable `0x483048` at the sound object's `+0x571C`.

**Language** (`speech_set_language`, `0x29EAB8`): the profile's language (bits 22–24 of the word at `0x535010`, `speech_language_code`: 1 English, 2 French, 4 German, 8 Spanish) mounts `data/audio/<language>.big` and restarts the speech system with section `CHAR` of `speech.inf`; the same code is the DJ lines' first argument.

**Rider lines** (cat 4): each needs the speech level on (`rider_speech_allowed`), not blocked, the rider before the finish, local or the focused one, channel 0 free, and within 30 m of a listener (`0x288868` with `gp+0x600` = 30). Events by the event's peak:

| When | Peak 1 / 2 / 3 | From |
|---|---|---|
| A takeoff with ≥ 4.0 s predicted | `0x2084` / `0x2083` / `0x2091` | `speech_takeoff_line` (`0x29F9F0`) |
| Reaction 1 (a scored landing) | `0x2082` / `0x209A` / `0x209C` | `speech_reaction_line` (`0x29FCA8`), from `rider_reaction` |
| Reaction 2 (an Uber landed) | `0x2090` / `0x209B` / `0x209D` | the same |
| Leaving a crash | `0x2088` / `0x20A0` / `0x20A1` (argument 1, or 3 outside two modes) | `speech_crash_leave_line` (`0x2A0000`) |
| A bump (the rider, local, when the caller's flag is set; a grunt first) | `0x2077` | `speech_bump_line` (`0x2A0B98`), from `rider_bump` |
| A press | `0x20B8` | `speech_press_line` (`0x2A1288`), from `press_depth` |

**Knocks and passes** (both riders normal-outfit (`0x123168` = 0), before the finish, one of them local or focused, a game setting `[gp−0x84C]+0x550` = 2): the mood (`speech_rivalry_mood`, `0x2A1548`) is 2 with only two riders, both local, or either's aggression (`ai_aggression`) ≥ 2, else the rivalry level (`0x155B20`: 0, 1, 2). A knock (`speech_knock_lines`, `0x2A0758`; the knocked rider grunts first, forced): mood 2 the knocked says `0x208F`, 1 `0x207E`, 0 `0x2078` and the knocker `0x208E` (and nothing more); then the knocker `0x208A`. A pass (`speech_pass_lines`, `0x2A0288`, from `sound_place_change`, at least 600 ticks after the race's start (`+0x582C`), both near the same listener, the gap along the passed rider's heading between 670.56 and 1,788.16 cm, argument 2 from 1,341.12 cm): mood 2 the passer `0x2081` and the passed `0x207F`; else the passer `0x2080` (plus a code `0x2A1A70` | 0x1000) and the passed `0x207D`.

**Grunts** (`sound_grunt`, `0x29F388(sound, rider, kind, force)`: from `rider_crash` (kind 0), `crash_phase_ground` (1), knocks (0, forced), `speech_bump_line` (2)): the speech level on, not blocked; another rider's grunt is skipped (unless forced) while channel 0 plays that character's line, a grunt stops its own character's line (`speech_cut_rider`); before the finish; not while a category-3 queue entry plays. The bank (`grunt_bank`): 14 for player index 0, else 15. In bank 14 the slot is random 0–2 (kind 1), random 3–5 (kind 0) or cycles 0–5 (kind 2, `+0x5734`); in bank 15 it is the character's slot × 2 (+1 for kind 1) (`grunt_character_slot`: the character for variant 0, 6 for variants 14, 16, 21, else 7). Volume by curve table 3 of the rider's speed (`grunt_volume`: xs 500, 1000, 1500, 2000, 2500, ys 60, 75, 90, 100, 127), mix 4 with the character as sub-index, the rider's listener (`sound_view_for_rider`), falloff 30 m for a local rider, 100 m for others (cutoff the same), at the rider; queued as category 3 for 50 frames.

**The DJ** (cat 2; `dj_allowed`: not blocked and cat 2's level not 0; all priority 10). The lines: `0x20E5` (`dj_line_20e5(a, b)`, arguments 1/2 and 1/2: the welcome), `0x212B` and `0x20BA` (with the peak), `0x212C` (with `+0x5780`, then 1), `0x212D` and `0x20CC` (with an event code, `0x2A1900`), `0x20E6`, and the song announcement `0x20CF` (`dj_line_song`: SEDVALUE v as bit v of argument 5 when v < 100, bit v − 100 of argument 6 otherwise, none for 999 or < 0). Game code sets flags; `dj_next_line` (`0x2A40E0`) plays the first set one in this order and clears it: `+0x5768` welcome, `+0x5784` `0x212B`, `+0x576C` `0x20BA`, `+0x577C` `0x212C`, `+0x5770` `0x212D`, `+0x5788` (`0x2A0E60`), `+0x5774` the song, `+0x574C`/`+0x5750` banter, `+0x5754` short banter, `+0x5758` `0x20CC`, `+0x5740` `0x20E6`; then `+0x5744` a line about a rider (`0x2A1128`). **Banter** (`dj_banter`, `0x2A2B78`): eight topics (five when short), chosen at random among those not yet used (`+0x573C`), the set refilling once all are used (topic 3 then stays out when the backend reports both rewards 4 and 5 (`reward_medal`) for the player's character at this peak); the very first banter is topic 0 with topic 3 queued for the next (`+0x5798`, a pending topic goes first). Topics: 0 `0x2A1EB0`, 1 `0x2A20F8`, 2 `0x2A1D40`, 3 `0x2A2738`, 4 `dj_line_212c`, 5 `0x2A1F88`, 6 `0x2A2040`, 7 `0x2A1DF8` (not read). `0x2A4498` can veto a banter. The flags are set by the DJ timers (`dj_timer_fired`, `0x28E270`, record `0x4A2FE8`: kind 0 welcome + `+0x576C` (+ `+0x577C`, `+0x5780` = 2 on peak 1), 1/2 the welcome (two forms) + banter, 3–5 the song (`+0x5774`, with per-event first-time flags), 7 the welcome + song + `+0x5784`), by the zones, the game events and Go. At the race's enter `dj_race_intro` (`0x2A47A0`) sets a timer: the song's announcement (kind 4), or in a mode `0x2A3CB8` kind 2. At Go, `dj_go_lines` (`0x2A2E98`: the welcome, then the song) or the PA's `pa_go_line`.

**The PA** (cat 3, `pa_allowed`, priority 11): `0x20C3` at Go (`pa_go_line`, with the event's code); `0x20C4` (`pa_rider_line`, `0x2A31F8`, from WorldPainter triggers at `0x2B6278`): a rider's name code (`0x2A1A70`) and a code by the rider's `+0xEC` (0–5 → 1, 2, 4, 8, 0x10, 0x200), or in a mode `0x2A3F70` a 1 s timer (record `0x4A3080`).

**The announcer** (cat 10, `arcade_speech_allowed`, priority 12, the rider before the finish): `0x20A8` the trick level (`arcade_level_line`), `0x2145` the rider effects (`arcade_effect_line`), `0x2133` tricks (`arcade_trick_line`: argument 2 when the level reaches 10, 1 from `sound_trick_sequence_end`, 8 from `sound_trick_piece_end`).

## The crowd

`crowd_create` (`0x2A6AA0`, called twice from the world banks' load) reads `crowd.inf`'s `GLOBAL` section, then the track's (all empty in the shipped file): for levels 1–3, TRICKn, FALLn and ANTICIPATEn (`.eam` files: EA MIDI sequences played on the crowd's MIDI bank, `MIDIBANKS` `0x2A7E68`) and ATTACKn, DECAYn, MAXBENDn (floats; 1.0, 4.0 and 32.0 for all three levels). It holds 400-byte instances (the count passed in; indexed by the rider's view, `+0x870`); `crowd_tick` steps each (`sound_emitter_update`).
- **Anticipation**: `crowd_anticipate` (state `+0x180` = 1) when the focused rider takes off with more than 2 s predicted (`takeoff_cue`); it ends (`crowd_anticipate_end`) at a landing whose float is ≤ 0 or a crash whose severity is 0.
- **Cheers**: `crowd_cheer(level)` from `sound_landing` by its float: < 0.25 TRICK1, < 0.65 TRICK2, else TRICK3.
- **Falls**: `crowd_crash_reaction` (`0x295F18`, from `rider_crash`) for the focused rider of its view: |severity| < 0.25 FALL1, < 0.65 FALL2, else FALL3; and the music's intensity ramp restarts.
- `crowd_instance_cheer` (`0x2A61C8`; `crowd_instance_fall` the same for FALL) stops the instance's last sequence and plays the level's at the instance's place, at its volume (`+0x178`) and mix scalar (`+0x17C`), unattenuated, for its view; `+0x188` gets ATTACK + DECAY.

## More one-shots (2026-10-06)

All for a human rider only, not while blocked, no position, mix 9 unless said.
- **Meters** (`meter_sounds_tick`, each human player): the boost meter (Rider `+0x790` → `+0x1B0` → `+0x3A8`: value / max) in tenths: climbing into a new tenth plays MAIN 101 at 127 after 150 ms, its pitch the player's value (`+0x5FE8`, set to 0x1000 by `meter_pitch_reset` from `rider_meter_add`), which then rises by 0x100. The trick level's timer (Rider `+0x2F0` × 2, floored) counting down through 12, 10, 8, 6, 4, 3, 2, 1: MAIN 104 at 127, while racing (GameModule `+0x214` = 4) and before the finish.
- **Level 10** (`trick_level_max_tick`): the focused rider's level (`+0x2F4`) reaching 10 while racing: the announcer, argument 2.
- **Time warning** (`time_warning_tick`): with the race timer (GameModule `+0xC0`) counting (`+0x88`, and bit 9 of `0x5302D0` clear), the whole seconds left (round(`+0x78` / 60) − the race world's ticks / 60, mod 3600) at 10, 8, 6, 4, 3, 2, 1: MAIN 78 after 450 ms.
- **First place** (`sound_place_change`, `0x299B50`, from `0x10F998`, while racing with two riders or more): taking first place plays MAIN 109, queued as category 1 for 200 frames, unless one plays; a place gained or lost asks for the pass lines.
- **Tricks**: `sound_trick_sequence_end` (from `trick_sequence_end`: MAIN 103; the announcer, argument 1, when the old level was below 4 and the new one is 4–8), `sound_trick_piece_end` (the announcer, argument 8), `sound_trick_loop_start` (MAIN 102, held at `+0x5FDC`, from the rider's messages at `0x118B78`; stopped by `sound_trick_loop_stop` at the race's resets and overlays), `sound_counter_wrap` (MAIN 77 when a counter mod 100 falls, from `0x118080`; the last at `+0x5FAC`), `sound_level_lost` (MAIN 105, from `0x118CD4`, racing, before the finish), `sound_rail_uber` (MAIN 108, from `rail_uber_check`), `sound_boost_end` (from `rider_boost`: the boost count `+0x59E4` falls, and at 0 the boost loop stops).
- **The zone loop** (`zone_sound_tick`, mix 5): when the first rider's path record (`+0x430`, its low byte) changes: below progress 22 (`+0x434`) bank 9 slot 0 starts (`zone_loop_start`, when `+0x6C74`; voice `+0x5FC8`) and `zone_loop_keep` restarts it whenever it ends; from 22 on it stops (`zone_loop_stop`, a 5.03 s fade) and every voice of banks 8 and 9 fades out over 5.03 s (`voices_stop_by_bank`).

## Lifecycle

- **Load** (the GameModule's `+0x14`): `0x285FD0`, the world banks, trims set 1, the crowd.
- **Enter** (`audio_race_enter`, `0x286510`, from `+0x2C`): the profile's radio mode and list; a race song started (cue 0, 0x24 in split screen `[0x535611]`) unless `pktrans` plays; the WorldPainter layers bound; the music requests cleared, `+0x5FC0` = 50; the mix restored; 23 per-event first-time flags from the backend (`+0x579C`, `0x145D38`) outside split screen; `music_cue_reset`; `audio_race_start_sounds` (`0x286B48`: audio state 6, `0x2B6628`, the board loops, the race world's tick into `+0x582C`, and `0x2A3708` in split screen); `dj_race_intro`.
- **Restart** (`audio_race_restart`, from `0x230298`; `audio_race_restart_event`, from `0x230170`, for big-air-like events with the timer's `+0x70` ≤ `+0x5824`): `audio_race_sound_reset` (`0x286ED8`: the takeoff flags, the trick loop, the mix restored, `0x2B6628`, every rider's tumble loops, the boost loop) and a category-0 queue marker unless one is queued.
- **Leave** (`+0x1C`): `audio_race_leave` (`0x2867A8`: resume, state 0, the song stopped, the zone loop, the DJ flags cleared (`0x2A4278`), `sounds_stop_all`, the layers released, the world slots cleared (`0x297DD8`), `0x2880D8`, the timers (`0x2ADAC8`), all voices, the speech) then `audio_race_unload` (`0x286928`: the crowd cleared, banks and streams unloaded, `0x289F58`, `0x29F308`).
- **Overlays**: request 0x22 → `sound_overlay_stop` (`0x29EA40`: the first rider's tumble loops, the trick loop, the boost loop); a script's request 8 → `sound_rider_effect` kind 4.

## Other code in the area

- `0x280118`–`0x2848D0` belongs with the data area (its callers are `0x275000`–`0x27A000`): a script database (`BXScriptDatabase`, `InSeqHeap`), script sound bank records (`tScriptSoundBankInfo`), a video player (`VidEnginePlayer`), cue lists; it includes the character sound table `0x280270` (above) and `0x2A1700`'s caller. Skimmed.
- `0x289D80`–`0x28BC00`: sound memory and banks (`CircFIFOBuff`, `AsyncSysBuffer`, `StaticSoundMem`, `DynamicSoundMem`, `BankInstances`); `0x28B980` loads a bank by path into a slot, `0x28BA38` asynchronously, `0x28BA10` unloads, `0x28BB08` unloads a stream. Skimmed.
- `0x2A7520`–`0x2A7E00`: the `.inf` reader (open `0x2A7520`, close `0x2A75B8`, next section `0x2A7830`, find a section `0x2A7920`/`0x2A7990`, the key `0x2A7AC8`, the section's end `0x2A7CB8`, read a string `0x2A7D20`, a float `0x2A7D98`, an int `0x2A7E00`). Skimmed.
- `0x2A7E68`–`0x2A8400`: the crowd's MIDI (`MIDIBANKS`; `0x2A8178` plays a sequence, `0x2A83E0` starts it). Skimmed.
- `0x2A89D8`–`0x2AAF28`: the PS2 sound manager (`PS2SoundManager`, `mSoundHeap`) and streams (`Stream`, `StreamArray`, `StreamBuffer`; `0x2AAAA0` opens, `0x2AAB30` a stream's state, `0x2AABA0` time left, `0x2AAD50` playing). Skimmed.
- `0x2ADCF0`–`0x2AF560`: not speech, as the first pass had it (corrected 2026-10-06), but PATH's platform layer `pathxSND` (its name string at `0x2ADCF0`): every function in it is called by PATH alone (*PATH*, above). `0x2AF5D0`–`0x2B0C70`: the speech system (`events.evt`, `headers.big`, `SpeechBank` `.hdr`, `.dat` files, `mSpeechInstance` on `audio/speech.big`, `SPCH_Init` `0x2B0A08`, `SpeechInstance` `0x2B0B88`). Skimmed.
- `0x2B1798`–`0x2B4110`: the music player (above) and its PATH glue.
- `0x3B4000`–`0x3C0000` (audio-low): EA's sound driver, host side, called mostly by the library: the driver lock (`0x3B53F0`/`0x3B5428`, a counter at `0x50A45E`), its default config (`0x3B4928`), its memory allocator (`0x3B57B0`, a list of 8-byte block records), voice controls (`0x3B79C0` volume, `0x3B7A00` a fade in ms, `0x3B7BF0` the low-pass, `0x3B7CB0` the master volume, `0x3B8608` true once a voice has ended), plus what is listed in the table. Library code: one line per family.

## The port

`ssx3_ride::sound::BoardSounds` keeps the readings, classes and smoothed values and gives each loop's bank, slot, volume and pitch per tick; `ride_sound.rs` starts and restarts the voices and runs `audio::Spatial` (the 3D update) against the chase camera. Each sound carries its category (above, *What they are*), and its volume is × that category's scalar × the driver's master (`ssx3_audio::mix::Mix`, `audio::Mixer::gain`): a positioned voice each tick, one without a position as it starts. Its choices: the sound tick runs with the race at 60 Hz (the game's runs once a frame); the camera space is taken as x right, y down, z ahead (the listener 25 cm above and 1 m ahead of the eye); stereo pan = sin(azimuth), equal power; volume linear, the driver's 127 at 0.7; the countdown 3 s (beeps at 3, 2 and 1 s left); a rail's surface 4 (the port's rails carry none); the smoothing per rider; rider 0 is the human and the focus; the crash impacts' variant comes from a hash of the rider's position (the game's from the sound object's generator, `0x2ADC88`, which is `rand_clock`); the tumble loops stop at once.

## Open

- Hear the pitch override in PCSX2 (the voices' `+0xB0` while riding).
- The library's volume scale and stereo speaker angles.
- The rails' surface; what the AI interface's `+0x3C` (player index) returns.
- Banks 8 and 9 (the slides' and some world sounds'); the other events: native 107 and the ambient emitters (above), `0x29D608` (from `0x306FBC`).
- Music (2026-10-06): the cues and events are now the maps' events (*PATH*): what each song's events do is in its `.mpf`, to be dumped per song by the port's parser; who sets the song's air flag `+0x4C`; `sound_set_preset`'s callers; `sound_game_blocked`'s state record (GameModule `+0x28`); the finish camera's record (GameModule `+0xC0`, word 6 + `[0x536108]`: the character?).
- PATH (2026-10-06): hear in PCSX2 that a playlist song's fades are really silent (`+0x6280` clear) and that the loops come in on the main stream's beat; the 16.7 ms clock and the two service rates (12 Hz main, 100 Hz driver) for the port's timing; `0x2AE1E8` (the platform stream's open: its arguments 4 and 6, 150 for the main stream and 0 for the loops) and `0x2AE980` (the play position) not read in full; byte 5 of a node's word 1 (0x10) and word 2 bits 4–7 (4) unknown.
- Speech: the SED library (`0x3D7xxx`) and the event data (`events.evt`), which turn an event id and its arguments into a sample; the DJ's banter topics and `0x2A0E60`, `0x2A1128`; the speech `+0x5744`/`+0x5748` line; `0x29EFD8` (the speaker code).
- The crowd's instance update (`sound_emitter_update` revisited as the crowd's), the anticipation's start in the instance, CROWDPATCH1–6 (named in `crowd.inf`'s comments, not seen in the code yet).
- The audio frame runs per drawn frame: check in PCSX2 whether fades and the intensity ramp slow down when the game drops to 30 fps.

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
| `0x2943A0` | `takeoff_cue` | read | The takeoff's speech line and crowd anticipation, or the retry flag. |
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
| **2026-10-06** | | | **Audio, first pass** |
| `0x2848D8` | `audio_system_create` | read | Allocates and builds the sound object once (`SSXAudioSystem`, 0x7780 bytes). |
| `0x285920` | `audio_tick` | read | The audio frame (above). |
| `0x2AB680` | `audio_tick_systems` | read | Bank monitor, crowd, voice manager, music, speech, streams. |
| `0x285908` | `audio_set_state` | read | `+0x6474` (0 off, 1 front end, 6 race). |
| `0x287428` | `sound_set_category_level` | read | A category's level × trim × fader × option. |
| `0x288A40` | `sound_set_trims` | read | Trim sets 0 (front end) and 1 (race). |
| `0x288C88` | `sound_set_preset` | read | Six level presets. |
| `0x287738`, `0x287970` | `mix_fade`, `mix_fade_tick` | read | Category faders, at once or ramped. |
| `0x287C28`, `0x2848C8` | `mix_duck`, `mix_duck_mask` | read | The duck (mix 0) and its release (mix 3). |
| `0x288520` | `mix_option_ramp_tick` | read | Ramps the option levels. |
| `0x289558` | `mix_set_music_fader` | read | Cat 1's fader at once, when it changes. |
| `0x2893B0` | `music_envelope_tick` | skim | A byte table into the music's fader. |
| `0x287CF0` | `mix_load_config` | read | Parses `mix.inf`. |
| `0x287100` | `options_volume_to_level` | read | Slider 0–11 → 0–1. |
| `0x287138`, `0x2871B0`, `0x287248` | `options_set_music_volume`, `options_set_sfx_volume`, `options_set_speech_volume` | read | The sliders' categories. |
| `0x287280`, `0x2872F8` | `options_set_dj`, `options_set_arcade` | read | The DJ and arcade switches. |
| `0x287398`, `0x2873C8`, `0x2873F8` | — | skim | The sliders read back (× 11). |
| `0x291160` | `sound_thunder` | read | Bank 8 slot 16 per lightning flash. |
| `0x290E08`, `0x291100` | `sound_wind_start`, `sound_wind_stop` | read | MAIN 32 during big air. |
| `0x28C5F0` | `music_air_tick` | read | Big air: the music dips, loops and wind rise. |
| `0x28ED28` | `music_intensity_tick` | read | The ramp 0–127 over 800/1000/1200 frames. |
| `0x28EE30` | `music_intensity_restart` | read | Restarts the ramp. |
| `0x289940` | `sound_rider_level_class` | read | Average stat level < 4, < 8, else. |
| `0x294F30` | `sound_queue_tick` | read | Drops ended or expired queue entries. |
| `0x295678` | `sound_queue_set_deadline` | read | A category's entries' deadline. |
| `0x2944D8`, `0x2945C8` | `takeoff_cue_retry`, `takeoff_cue_clear` | read | The takeoff cue's per-player retry flags. |
| `0x28F1A0`, `0x28F050`, `0x28F0F0` | `music_play_named`, `music_event`, `music_cue` | read | The music interface (vtable `0x482FF8`). |
| `0x2B32C8`, `0x2B3560` | `music_start_song`, `music_start_song_frame` | read | A frame with the mix scalar; finds the song by name; `song_create`. |
| `0x2B37E8` | `music_stop` | read | Timers cancelled, banks freed, song ended. |
| `0x2B38B0`, `0x2B38E8` | `music_send_event`, `music_cue_once` | read | Events to the song; cues once per value. |
| `0x2B3950`, `0x2B1E48` | `music_set_intensity`, `song_set_intensity` | read | PATH `0x3D08C0` on the main stream. |
| `0x2B3A38`, `0x2B2110` | `music_set_volume`, `song_set_volume` | read | PATH `0x3D5058` on the loop stream (× 100). |
| `0x2B39C0` | `music_set_air_byte` | read | The song's level byte `+0x40`. |
| `0x2B39E8` | `music_set_tick_volume` | read | Song `+0x54`: the tick drives the volume. |
| `0x2B4410`, `0x2B4430` | `music_air_flag`, `music_air_flag_clear` | read | Song `+0x4C`. |
| `0x2B45A0` | `music_ducks_to_loops` | read | The song's DUCKTOLOOPS (1 without a song). |
| `0x2B46E8`, `0x2B4708` | `music_set_tag`, `music_get_tag` | read | Song `+0x58`. |
| `0x2B4630` | `music_current_sedvalue` | read | The current song's SEDVALUE. |
| `0x2B3798`, `0x2B37C0` | `music_pause`, `music_resume` | read | The song paused, resumed. |
| `0x2B3A70`, `0x2B2140` | `music_fade_out`, `song_fade_out` | read | The song's voice faded over seconds. |
| `0x2B2278` | `song_path_status` | read | PATH's status; −1 not playing. |
| `0x2B1DF0` | `song_event` | read | PATH event, held until playing. |
| `0x2B1978` | `song_create` | read | A SongInstance: buffers, volume, music.big or music2.big. |
| `0x2B1F08` | `song_tick` | read | Opens the streams; per tick low-pass and volume. |
| `0x2B1E88` | `song_set_lowpass` | read | LOWPASS to the stream's voice. |
| `0x2B25E8` | `music_load_config` | read | Parses `music.inf`. |
| `0x2B3E18`, `0x2B3E48`, `0x2B3E78` | `music_song_title`, `music_song_artist`, `music_song_album` | read | A song's strings. |
| `0x289248` | `playlist_load` | read | A `playlist.inf` section into the mask. |
| `0x2B3C10`, `0x2B3D98` | `playlist_add`, `playlist_set_mask` | read | Songs into the playlist. |
| `0x2B3FE0`, `0x2B3EA8` | `playlist_next`, `playlist_select` | read | The next song (by category); the n-th. |
| `0x2B3D88` | `playlist_shuffle_empty` | read | Empty. |
| `0x28D1B0` | `music_pick_race_song` | read | Random start, 1–11 steps, not the last song. |
| `0x28D5C8` | `music_event_category` | read | The event's CATEGORY. |
| `0x2A1B48` | `event_peak` | read | Peak by event kind. |
| `0x2A3E08`, `0x2A3E80`, `0x2A3EF0`, `0x2A3F60`, `0x2A3D58` | `event_kind_is_race`, `_slopestyle`, `_bigair`, `_superpipe`, `_14_16` | read | Event kind ranges. |
| `0x2A3E90`, `0x2A3D10` | `event_is_bigair_or_mode2`, `event_current_is_14_16` | read | On the current event. |
| `0x2A4040`, `0x2A4090`, `0x2A3FF0` | `game_mode_is_6_8`, `_9_11`, `_6_11` | read | The byte `0x535612`. |
| `0x28CCC0` | `music_start_race` | read | The race's music (above). |
| `0x28DE28` | `music_request_tick` | read | Pending music requests. |
| `0x2895D0`, `0x28D6B0` | `music_zone_rider_tick`, `music_zone` | read | Music regions. |
| `0x28D358`, `0x28D468`, `0x28D500` | `music_section_enter`, `music_section_exit`, `music_section_release` | read | Sections and their owner. |
| `0x28D5C0` | `music_section_active` | read | `+0x623C`. |
| `0x28DC18`, `0x28DC30` | `music_cue_changed`, `music_cue_reset` | read | The last zone cue. |
| `0x28DC40`, `0x28DD90` | `music_change_song`, `music_change_retry` | read | Next song with the DJ's announcement. |
| `0x28DDB0` | `music_change_timer` | read | Waits for the old song, posts a request. |
| `0x28D688` | `music_mode_allows_cues` | read | Radio mode 0, 1 or 3. |
| `0x28E5E8` | `music_game_event` | read | Game events 19–25. |
| `0x28F808` | `music_next_song` | read | Next song now (overlay). |
| `0x28BCA0`, `0x28BFF8` | `music_set_radio_mode`, `music_set_custom_playlist` | read | Radio modes; the profile's list. |
| `0x288808` | `sound_game_blocked` | read | GameModule `+0x28` (the `Replay`) in state 1–9: a replay plays. |
| `0x285CD8`, `0x285F28` | `audio_fe_enter`, `audio_fe_leave` | read | The front end's banks and music. |
| `0x28EE68` | `fe_music_screen` | read | Screen number as the cue. |
| `0x28F960`, `0x28F980` | `fe_music_stop`, `fe_music_restart` | read | The charsel song. |
| `0x286510` | `audio_race_enter` | read | Above. |
| `0x286B48` | `audio_race_start_sounds` | read | State 6, board loops. |
| `0x2867A8`, `0x286928` | `audio_race_leave`, `audio_race_unload` | read | Above. |
| `0x286DC8`, `0x286E30` | `audio_race_restart`, `audio_race_restart_event` | read | The sound reset and a queue marker. |
| `0x286ED8` | `audio_race_sound_reset` | read | Above. |
| `0x289898`, `0x2898E0` | `audio_pause`, `audio_resume` | read | Pause and resume voices, song, speech. |
| `0x29CB50` | `voices_pause_all` | read | Every voice paused. |
| `0x294C70` | `sound_pause_click` | read | MAIN 0 at mix 5. |
| `0x2909E8` | `sound_play_simple` | read | (bank, slot), mix 5, no position. |
| `0x29EA40` | `sound_overlay_stop` | read | Tumble, trick and boost loops stopped. |
| `0x29CFB8`, `0x29D098`, `0x29D3A0`, `0x29D338` | `zone_sound_tick`, `zone_loop_start`, `zone_loop_stop`, `zone_loop_keep` | read | The zone loop. |
| `0x2AD378` | `voices_stop_by_bank` | read | Stops or fades every voice of a bank. |
| `0x29B540` | `zone_bank_load` | read | Bank 3 by name. |
| `0x29A868` | `meter_sounds_tick` | read | Boost meter and level timer ticks. |
| `0x29A830` | `meter_pitch_reset` | read | The meter tick's pitch to 0x1000. |
| `0x29B460` | `trick_level_max_tick` | read | Level 10: the announcer. |
| `0x29C9D0` | `time_warning_tick` | read | Beeps in the last 10 s. |
| `0x299B50` | `sound_place_change` | read | First place; pass lines. |
| `0x29B158`, `0x29B508` | `sound_trick_sequence_end`, `sound_trick_piece_end` | read | MAIN 103; announcer. |
| `0x29AE08`, `0x29B0E8` | `sound_trick_loop_start`, `sound_trick_loop_stop` | read | MAIN 102. |
| `0x29A500` | `sound_counter_wrap` | read | MAIN 77. |
| `0x2994E0` | `sound_level_lost` | read | MAIN 105. |
| `0x299898` | `sound_rail_uber` | read | MAIN 108. |
| `0x299000` | `sound_boost_end` | read | The boost count; the loop stops at 0. |
| `0x2A7190` | `sound_push_frame` | read | Pushes a default parameter frame. |
| `0x2AD5B0` | `timer_init` | read | A timer's delay, record and five arguments (`+0x18`–`+0x28`). |
| `0x2B1180`, `0x2B1448` | `speech_queue`, `speech_queue_tick` | read | The anti-repeat list. |
| `0x2B09A0`, `0x2AF9B0`, `0x2AFFB8` | `speech_tick`, `speech_channel_tick`, `speech_channel_idle` | read | Channels; DJ lines when idle. |
| `0x2B0B50`, `0x2B0ED8` | `speech_channel_free`, `speech_stop` | read | A channel's state; stop it. |
| `0x2B1480` | — | skim | `0x2AFA38` on a channel, after a line is asked. |
| `0x285220` | `speech_play_stream` | read | A line's stream as a voice. |
| `0x29EC08`, `0x29ED28` | `speech_category_by_name`, `speech_mix_scalar` | read | The category by sample name; the DJ's duck. |
| `0x29EAB8`, `0x29EEC0` | `speech_set_language`, `speech_language_code` | read | The language's big file and code. |
| `0x29EE00`, `0x29EE50`, `0x29EDC8`, `0x29EE88` | `dj_allowed`, `pa_allowed`, `rider_speech_allowed`, `arcade_speech_allowed` | read | Cat 2, 3, 4, 10 levels not 0. |
| `0x29F9F0`, `0x29FCA8`, `0x2A0000` | `speech_takeoff_line`, `speech_reaction_line`, `speech_crash_leave_line` | read | Rider lines. |
| `0x2A0758`, `0x2A0B98`, `0x2A1288` | `speech_knock_lines`, `speech_bump_line`, `speech_press_line` | read | Rider lines. |
| `0x2A0288`, `0x2A1548` | `speech_pass_lines`, `speech_rivalry_mood` | read | Passing lines; the mood. |
| `0x2A0D50`, `0x2A0DE8` | `speech_cut_rider`, `speech_is_riders` | read | Channel 0's line by speaker. |
| `0x29F388` | `sound_grunt` | read | Grunts. |
| `0x29F0A0`, `0x29F348`, `0x290968` | `grunt_character_slot`, `grunt_bank`, `grunt_volume` | read | Grunt slot, bank, volume. |
| `0x29F120` | `grunt_banks_load` | read | Banks 14 and 15. |
| `0x288748` | `sound_view_for_rider` | read | A rider's listener. |
| `0x2A47A0` | `dj_race_intro` | read | The intro timer. |
| `0x28E270` | `dj_timer_fired` | read | DJ timer kinds → flags. |
| `0x2A40E0` | `dj_next_line` | read | The DJ flags in order. |
| `0x2A2B78` | `dj_banter` | read | Eight topics. |
| `0x2A2418`, `0x2A27F8`, `0x2A2360`, `0x2A28B0`, `0x2A2958`, `0x2A2290`, `0x2A2500` | `dj_line_20e5`, `_212b`, `_20ba`, `_212c`, `_212d`, `_20cc`, `_20e6` | read | DJ lines by event id. |
| `0x2A2588` | `dj_line_song` | read | The song announcement. |
| `0x2A2E98` | `dj_go_lines` | read | At Go. |
| `0x2A3128`, `0x2A31F8` | `pa_go_line`, `pa_rider_line` | read | PA lines. |
| `0x2A3928`, `0x2A3BE0`, `0x2A3B08` | `arcade_level_line`, `arcade_effect_line`, `arcade_trick_line` | read | Announcer lines. |
| `0x2A6AA0`, `0x2A6D68` | `crowd_create`, `crowd_load_levels` | read | `crowd.inf`. |
| `0x2A6A40`, `0x2A6878` | `crowd_tick`, `crowd_destroy` | read | Instances stepped; torn down. |
| `0x2A7130`, `0x2A6518` | `crowd_anticipate`, `crowd_instance_anticipate` | read | State 1. |
| `0x2A7160`, `0x2A6530` | `crowd_anticipate_end`, `crowd_instance_anticipate_end` | read | Stops it. |
| `0x2A70D0`, `0x2A61C8` | `crowd_cheer`, `crowd_instance_cheer` | read | TRICKn. |
| `0x2A7100`, `0x2A6370` | `crowd_fall`, `crowd_instance_fall` | skim | FALLn (the instance side by symmetry). |
| `0x295F18` | `crowd_crash_reaction` | read | Falls by severity. |
| `0x2A6C60`, `0x2A4A90`, `0x2A4A20`, `0x2A4950`, `0x2A49C8` | — | skim | The crowd's clear, instance constructor and level records. |
| `0x280118`–`0x2848D0` | — | skim | Script database, video player, cue lists (the data area's). |
| `0x289D80`–`0x28BC00` | — | skim | Sound memory, bank loading. |
| `0x2A7520`–`0x2A7E00` | — | skim | The `.inf` reader. |
| `0x2A7E68`–`0x2A8400` | — | skim | The crowd's MIDI. |
| `0x2A89D8`–`0x2AAF28` | — | skim | The PS2 sound manager, streams. |
| `0x2AF5D0`–`0x2B0C70` | — | skim | The speech system's loading (from `0x2ADCF0` to `0x2AF560` is `pathxSND`, below). |
| `0x3B4000`–`0x3C0000` | — | skim | EA's sound driver, host side (library). |
| `0x285AC0` | `sound_focus_rider` | read | (−1) the local human rider (`+0x874` and `+0x87C` set) in the best place (lowest `+0xEC`), else the first; (−2) the first such; (n ≥ 0) the rider of view n; while blocked, the GameModule's `+0x40` record's `+0x18`. |
| `0x2880D8`, `0x288098`, `0x2884D0` | `mix_apply`, `mix_level`, `mix_ramp_start` | read | A `mix.inf` mix onto the option ramps (*Categories and the mix*). |
| `0x2899C0`, `0x289720`, `0x289710` | `music_zone_mix`, `music_zone_ambience`, `music_ambient_mode` | read | The Mix and Ambience layers; radio mode 2. |
| `0x28CA70`, `0x28CB20` | `music_start_side`, `music_finish_cam` | read | `pktrans` at the start side; `chartune` and a rider's cue at the finish camera. |
| `0x286BC8` | `audio_rider_finish` | read | Cheer, loops stopped, cue 10 or 0x24, PA and DJ lines. |
| `0x29D408` | `music_challenge_end` | read | Cues 0x21, 0x22, 0x26 by the result; event 8. |
| `0x28F2E0`, `0x28F3A0`, `0x28F490` | `music_overlay_start`, `music_overlay_stop`, `music_overlay_sound` | read | Overlay music. |
| `0x28EF28`, `0x28F280`, `0x28ECB8`, `0x28D2C8`, `0x286FD0` | `music_replay_start`, `music_set_next_event`, `music_request_new_song`, `music_peak_check`, `music_session_start` | read | *More music hooks*. |
| `0x294CA0` | `fe_sound` | read | A front-end sound by id (0/9 → 3, 1/10 → 4, 2/11 → 2, 3/12 → 1, 4/13 → 13, 7 → 16, 8 → 17, 14 → 18, 15 → 7; 5, 6 none) through the object's `+0xC` interface; 29 callers in the menus. |
| `0x284950` | `sound_object_destroy` | read | The sound manager's `+0x1D4` interface told 3, the global (`gp+0x428`) cleared. |
| `0x2B1E68` | `song_set_lookahead` | read | `path_set_lookahead` on the main stream; its only caller (`0x2B3988`) has none. |
| `0x284F38` | — | skim | The sound object's teardown: banks, streams (`0x2AA370`), the voice manager (`0x2AB1A0`), speech (`0x2B0AC8`), memory. |
| `0x2851D0`, `0x285C70`, `0x285CA8`, `0x285EF8` | — | skim | Small helpers reached only through pointers: `0x285C70` stops a crowd sound and a voice (`0x2A7440`, `0x2AD0E8`), `0x285CA8` a voice; `0x285EF8` empty. |
| `0x2869D0`–`0x286A40` (2) | — | skim | A world block's sound bank loaded (`0x28BB88`) and unloaded (`0x28BBB8`, the zone loop and its bank's voices stopped), from the chunk resolver. |
| `0x287648`, `0x287658`, `0x2876D8`, `0x287708` | — | skim | Category helpers: `0x287648` a level read (21 callers: the options and the `*_allowed` checks), `0x287658` `music_play_named`'s, `0x2876D8` and `0x287708` set a level (no callers). |
| `0x288668`, `0x2887E8`, `0x288868`, `0x288930`, `0x288A10` | — | skim | Listeners: `0x288868` a rider within 30 m of one (rider lines, impacts, landings), `0x288930` for bumps, `0x288668` for a view, `0x2887E8` a listener's place, `0x288A10` the view count (1 without a GameModule). |
| `0x2890C0`–`0x289198` (5) | — | skim | `sound_set_preset` wrappers (no callers), `wtrig_set_enabled`'s timer pair (`0x289128`, `0x289170`), a config read with the `.inf` reader at the sound object's build (`0x289198`). |
| `0x289378`–`0x2893A8` (2) | — | skim | Tiny accessors. |
| `0x289818`–`0x289840` (3) | — | skim | The rider's hooks: construct (empty), destruct (its timer cancelled, `0x292810`), anim sound (→ the three anim-marker players). |
| `0x289A30`–`0x289B18` (5) | — | skim | Hooks from the game manager (`0x228318`), the front end (`0x18B3B8`, `femodule_tick`), and the bank memory's release (`0x289B18`, 7 callers). |
| `0x28BC08`–`0x28BC60` (3) | — | skim | `DynamicSoundMem` wrappers. |
| `0x28C158` | — | skim | Starts a sound (no callers). |
| `0x28E238`, `0x28E5B0`, `0x28EFE8`, `0x28F248`, `0x28F428`, `0x28F458`, `0x28F7C0` | — | skim | Music glue: a game event to `music_game_event` (`0x28E5B0`, from `0x27BCB8`); the music stopped (`0x28EFE8` from `0x26F6A8`, `0x28F248` from `0x2018F0` when cues are allowed); a bank loaded and unloaded at the object's build and teardown; the overlay sound stopped with a fade (`0x28F7C0`); `0x28E238` no callers. |
| `0x28FA28`–`0x290080` (4) | — | skim | The crowd MIDI's bank and path (`mBank`, `mPath`: load, free); `0x28FD40`, `0x290080` start sounds (no callers). |
| `0x290C80`–`0x290CF8` (2) | — | skim | From `trick_tick`: the focused rider and the view count; the rider's physics mode (no callers). |
| `0x291158`, `0x296B40`, `0x297158`, `0x298AB0`, `0x29B688`, `0x29C140`, `0x2A18F8`, `0x2A4790`, `0x2AD6C0` | — | skim | Empty or one-store stubs (`0x2A4790` clears `+0x5818` and returns 1). |
| `0x28C5E8` | — | read | From `gamestate_countdown_tick`: stores its argument at `+0x6250`. |
| `0x292810`, `0x2945A8`, `0x2959F0` | — | skim | A rider's sound timer cancelled; `takeoff_cue`'s flag; a voice stopped (no callers). |
| `0x295DB0` | — | skim | A rider's impact on an instance ([worldpainter.md](worldpainter.md), *Impact sounds*). |
| `0x297C98`–`0x297DD8` (3) | — | skim | The world sound slots: cleared at the build, stepped each audio frame (ended voices stopped), cleared at the race's leave. |
| `0x299F48` | — | skim | `rider_reset_to_path`'s sounds: the intensity ramp restarted, the tumble loops stopped, a sound. |
| `0x29B690`–`0x29BDB0` (3) | — | skim | The three anim-marker sound players of `rider_anim_sound`. |
| `0x29CB98`, `0x29D3F8` | — | skim | Every voice resumed and the trigger sounds kept (`wtrig_keep_all`); a front-end hook (`0x1F75E8`). |
| `0x29D608`–`0x29D970` (3) | — | skim | An arcade sound and announcer line (the native at `0x306F68`); a challenge's end loops stopped; the stall's start sound (`state_stall_enter`). |
| `0x29E160`–`0x29E288` (3) | — | skim | The slides' sounds (`slide_slot_tick`, `sound_slide`). |
| `0x29EDB0`, `0x29EFD8`, `0x29F058`, `0x29F308` | — | skim | The envelope's mode; the speaker code and a rider's; a bank unloaded at the race's unload. |
| `0x2A0E60`, `0x2A0FA8`, `0x2A10B0`, `0x2A1128`, `0x2A13D8`, `0x2A14A0` | — | skim | More rider lines (speaker code, 30 m, anti-repeat), from `dj_next_line` and the scripts; front-end rider lines (`0x1A0390`). |
| `0x2A1700`, `0x2A1880`, `0x2A18B0` | — | skim | The cue lists' speech commands (a race song, DJ and PA lines); the scripts' rider lines. |
| `0x2A1900`, `0x2A1A70`, `0x2A1AC8`, `0x2A1B90`, `0x2A1CC8` | — | skim | Line helpers: the DJ's arguments, a rider's speaker code and its table. |
| `0x2A1D40`, `0x2A1DF8`, `0x2A1EB0`, `0x2A1F88`, `0x2A2040`, `0x2A20F8`, `0x2A21D8`, `0x2A2660`, `0x2A2738`, `0x2A2A18`, `0x2A2AC8` | — | skim | DJ lines by event id (the event, its peak, the rival, the language), from `dj_banter` and `0x2A4498`. |
| `0x2A2EE8`, `0x2A2FD8`, `0x2A3080`, `0x2A3430`, `0x2A3588`, `0x2A3708` | — | skim | PA lines (the finish, `0x2A3430`). |
| `0x2A37C8`, `0x2A3840`, `0x2A3A10` | — | skim | A cheer with the driver's status (no callers); announcer lines for boosts. |
| `0x2A3CB8`, `0x2A3D00`, `0x2A3D68`, `0x2A3DA0`, `0x2A3E10`, `0x2A3F00`, `0x2A3F70`, `0x2A3FB8` | — | skim | Backend queries: the current event a race (`0x2A3DA0`), slopestyle (`0x2A3E10`), superpipe (`0x2A3F00`), and flags. |
| `0x2A4278`, `0x2A42B8`, `0x2A42E8`, `0x2A4388`, `0x2A4440`, `0x2A4498` | — | skim | DJ state: flags cleared, the finish line, the welcome's condition, `dj_banter`'s choice. |
| `0x2A4710`, `0x2A4760`, `0x2A4890` | — | skim | A stream zone's timer (a native); channel 0's speaker for `music_game_event`; speech stopped at the start. |
| `0x2A48D0`, `0x2A4908`, `0x2A4B60`, `0x2A5A00`, `0x2A5A30`, `0x2A6018`, `0x2A6158`, `0x2A6570`, `0x2A65D8`, `0x2A66C8`, `0x2A6FE8`, `0x2A7000`, `0x2A7068`, `0x2A73A0`, `0x2A7440`, `0x2A74D0` | — | skim | The crowd's instances: build and teardown, the trigger volumes' crowd sounds (`0x2A73A0` start, `0x2A7068` volume, `0x2A7000` stop), voices stopped, the MIDI's load (`0x2A66C8`). |
| `0x2A8850`–`0x2A8978` (3) | — | skim | The crowd MIDI's start; the sound manager's frees. |
| `0x2AB1A0`, `0x2AB550`, `0x2AB610`, `0x2AB708`, `0x2AB740`, `0x2AB768`, `0x2AB8A8`, `0x2ABA10`, `0x2ABA20`, `0x2ABA60`, `0x2ABC88`, `0x2AC7F0`, `0x2AC858`, `0x2AC8A8`, `0x2ACB68`, `0x2ACC88`, `0x2ACFD0`, `0x2AD028`, `0x2AD080`, `0x2AD0C0`, `0x2AD0E8`, `0x2AD138`, `0x2AD200` | — | skim | The voice manager: teardown, a voice's end (`0x2AB768`), a record stopped (`0x2AB8A8`), its 3D values sent (`0x2ABC88`), one paused, resumed, stopped or faded (`0x2AC7F0`, `0x2AC858`, `0x2AC8A8`), all paused and resumed (`0x2ACFD0`, `0x2AD028`), stop helpers. |
| `0x2AD278`, `0x2AD318`, `0x2AD458`, `0x2AD4D0`, `0x2AD538`, `0x2AD570`, `0x2AD588`, `0x2AD658`, `0x2AD668`, `0x2AD698`, `0x2AD6A8`, `0x2AD6B8`, `0x2AD6F0`, `0x2AD7F0`, `0x2AD918`, `0x2AD938`, `0x2AD958`, `0x2ADAC8`, `0x2ADBB0`, `0x2ADC10`, `0x2ADC88`, `0x2ADCA8`, `0x2ADCD8` | — | skim | Voice handles (`0x2AD278` playing, `0x2AD318` stopped, 32 callers); the audio timers' list (`0x2AD668` remove, `0x2ADAC8` clear all); a driver tick callback registered at the audio system's creation (`0x2AD918` → `0x3B5460`); memory (`0x2ADBB0`, `0x2ADC10`); the sound object's random number (`0x2ADC88`). |
| `0x2B0D10`, `0x2B0D48`, `0x2B0D80`, `0x2B0E50`, `0x2B0F10`, `0x2B0F48`, `0x2B0F70`, `0x2B0F90`, `0x2B1070`, `0x2B1150`, `0x2B1248`, `0x2B14A8` | — | skim | The speech system's tail: accessors, a channel's stream state (`0x2B0F90`, `0x2B1070`), event lookups (`0x2B0D80` → SED `0x3D7B90`). |
| `0x2B1798`–`0x2B18C0` (4) | — | skim | The music player: a stream query, a song config's defaults, a free, the `SongInstance` (`song_create`). |
| `0x2B1CA0`, `0x2B1D40`, `0x2B1D98` | — | skim | The song's end (its PATH stream closed, `0x3D25B8`); pause and resume (the voice through `0x3B7B08`, and `path_pause`). |
| `0x2B21B0`, `0x2B21E8`, `0x2B2228`, `0x2B22A0`, `0x2B22F0`, `0x2B2328`, `0x2B2368`, `0x2B23B8`, `0x2B23E0`, `0x2B2420`, `0x2B2440`, `0x2B24A0`, `0x2B24E8`, `0x2B2578` | — | skim | The song's voice (`0x2B21B0`: the main stream's driver voice through `0x3D2B80`, 8 callers), random picks, and stream time and state helpers for the music's timed sounds. |
| `0x2B30C0`, `0x2B3988`, `0x2B3A00`, `0x2B3AA8`, `0x2B3B48`, `0x2B3BD8`, `0x2B3D10` | — | skim | The music player's teardown; uncalled setters (lookahead, low-pass); a music timer; playlist helpers. |
| `0x3D4C78`, `0x3D5018`, `0x3D5038` | `path_service`, `path_service_main`, `path_service_driver` | read | The service (*PATH*); its callbacks (0x20 from the main loop, 0x42 from the driver). |
| `0x3D4A60`, `0x3D4650`, `0x3D44A0` | `path_instance_service`, `path_find_leader`, `path_time_queued` | read | An instance's streams and events. |
| `0x3D1DE0`, `0x3D1EA0`, `0x3D2140` | `path_init`, `path_load_map`, `path_stream_open` | read | Set-up; a map into an instance; a stream. |
| `0x3D4FA0`, `0x3D4700` | `path_select`, `path_select_by_id` | read | An instance made current (`0x44F020`) under the lock. |
| `0x3D3870`, `0x3D32F0`, `0x3D3450`, `0x3D37E0`, `0x3D3BA0` | `path_schedule_next`, `path_choose_branch`, `path_walk`, `path_route`, `path_hand_over` | read | Choosing the next segment. |
| `0x3D3CF8`, `0x3D31A8`, `0x3D2E08` | `path_queue_segment`, `path_sync_beat`, `path_beat_info` | read | Queuing and the beat. |
| `0x3D1240`, `0x3D19D0`, `0x3D1878`, `0x3D16F8`, `0x3D1AD0`, `0x3D1BB8`, `0x3D1D10`, `0x3D1D68` | `path_post_event`, `path_events_tick`, `path_event_run`, `path_event_remove`, `path_event_add`, `path_event_copy`, `path_event_enable`, `path_events_enable_all` | read | Events. |
| `0x3CF780`, `0x3D06C8`, `0x3D0770`, `0x3D0818` | `path_action_run`, `path_action_skip_else`, `path_action_skip_block`, `path_stream_state` | read | Actions. |
| `0x3D08C0`, `0x3D5058`, `0x3D5E18`, `0x3D0B88`, `0x3D0D08`, `0x3D1118`, `0x3D2948` | `path_set_control`, `path_set_master`, `path_stream_set_master`, `path_pause`, `path_status`, `path_set_lookahead`, `path_stream_bank` | read | The game's interface (`path_status` fills 11 words: node, counter, lengths, play position; `path_stream_bank` gives the loops a bank, evicting the least recent `0x3D2C90`). |
| `0x3D5EC8`, `0x3D55E8` | `path_volume_ramp_start`, `path_volume_ramp_tick` | read | Fades. |
| `0x3D5810`, `0x3D5A38`, `0x3D5F48`, `0x3D5F98`, `0x3D54B8`, `0x3D51E8`, `0x3D5350`, `0x3D5E68`, `0x3D5EB0`, `0x3D5C58`, `0x3D5D38` | — | skim | The channel-level and effect ramps (step and start, like the volume's) and setters with no callers. |
| `0x3D4DE0`, `0x3D25B8`, `0x3D2770`, `0x3D2AF0`, `0x3D2B10`, `0x3D2B30`, `0x3D2B60`, `0x3D2B68`, `0x3D2B80`, `0x3D2BA8`, `0x3D2BF8`, `0x3D2C90`, `0x3D2D38`, `0x3D2DF8`, `0x3D43E8`, `0x3D4450`, `0x3D4520`, `0x3D45A0`, `0x3D4790`, `0x3D4E80`, `0x3D4F08` | — | skim | Streams and maps: a stream by id (`0x3D4DE0`), a stream closed (`0x3D25B8`, with `0x3D4790`), its driver voice (`0x3D2B80`), the bank list (`0x3D45A0`, `0x3D2C90`), status wrappers, the author string (`0x3D2DF8`). |
| `0x3D0668`, `0x3D07C8`, `0x3D07F0`, `0x3D0A20`, `0x3D0FC0`, `0x3D1158`, `0x3D11A8`, `0x3D11E0`, `0x3D1218`, `0x3D1220`, `0x3D1230`, `0x3D1238`, `0x3D1490`, `0x3D15D8`, `0x3D1C88` | — | skim | Event helpers (an action appended to a made-up event, `0x3D0668`), the debug print (`0x3D11A8`), callback setters, and API with no callers. |
| `0x2ADD70`, `0x2ADD48`, `0x2AF098` | `pathx_init`, —, `pathx_time_ms` | read | `pathxSND`: the callbacks registered; PATH's clock. |
| `0x2AE4D0`, `0x2AE7D0`, `0x2AECD0` | `pathx_queue`, `pathx_time_left`, `pathx_refresh` | read | Queuing a segment; the time left. |
| `0x2AF3E8`, `0x2AF208`, `0x2AF2A8` | `pathx_set_volume`, `pathx_set_channel_level`, `pathx_set_fx` | read | The three controls (volume only with `+0x6280`). |
| `0x2ADCF0`, `0x2ADD28`, `0x2ADE28`, `0x2ADE60`, `0x2ADEB0`, `0x2ADEE0`, `0x2ADF18`, `0x2ADF58`, `0x2ADFC0`, `0x2AE050`, `0x2AE0D0`, `0x2AE1A0`, `0x2AE1E8`, `0x2AE3B8`, `0x2AE490`, `0x2AE720`, `0x2AE760`, `0x2AE868`, `0x2AE8F8`, `0x2AE950`, `0x2AE980`, `0x2AF018`, `0x2AF150`, `0x2AF1A8`, `0x2AF1D8`, `0x2AF330`, `0x2AF4C8`, `0x2AF560` | — | skim | The rest of `pathxSND`: open (`0x2AE1E8`) and close (`0x2AE3B8`) a platform stream, banks (`0x2ADF58`, `0x2ADFC0`, `0x2AE050`, `0x2AE0D0`), start (`0x2AE720`), wants data (`0x2AE8F8`), the play position (`0x2AE980`), the current volume (`0x2AF150`), the last channel level and effect (`0x2AF1D8`, `0x2AF1A8`), a fade (`0x2AF330`), pause (`0x2AF4C8`), flush (`0x2AF560`). |
