# Audio, second pass: the sound object's bases, banks, streams, PATH's platform, the lines and the `.inf` reader

The functions in `0x2848D0`–`0x2B4000` that [sound.md](sound.md) and [speech.md](speech.md) left skimmed (round of 2026-10-12): 320 functions, every one decompiled or disassembled (five that Ghidra never made a function of from the ELF), their callers found with `code-calls`/`code-refs` and their gp words and strings resolved. sound.md's prose stays the reference for what plays when; this doc adds the plumbing under it (how the sound object is built out of its virtual bases, how banks reach the SPU, the streams, the timers' holders, PATH's platform layer) and the lines and helpers the first passes only named. Much of it is never heard by the player (constructors, destructors, accessors); each section says what is.

## The sound object and its bases (`0x284990`, `0x2AAF28`)

`[gp+0x428]` is built once by `audio_system_create` (`0x2848D8`): 0x7780 bytes, `sound_construct(this, 1, 0x1C, 3, arg)` (28 bank slots, 3 stream slots). GCC 2 virtual inheritance, so the layout is a set of shared bases reached through pointers:

| Where | What | Its vtables | Global |
|---|---|---|---|
| `+0x6C90` | the platform wrapper: word 0 the `PS2SoundManager`, `+4` vtable | `0x483570` | `[gp+0x6A4]` |
| `+0x6C98` | `BankInstances` (the 28 bank slots), whose `+0x1D8` is the voice manager (with the timer object and the parameter stack as its bases) | `0x483448` at `+0x1D4`, `0x4834B8` at `+0xAB0` | `[gp+0x53C]`; its base `[gp+0x538]`; the timer object `[gp+0x6A0]` |
| `+0x7768` | `StreamArray` (3 slots) | `0x483308`, `0x483328` | — |
| `+0x0` | the crowd | `+0xC` `0x483028` | `[gp+0x620]` |
| `+0x118` | the music player (its word 0 points at the `StreamArray`) | `+0x5558` `0x482FF8` | `[gp+0x714]` |
| `+0x5560` | the speech object (likewise) | `+0x571C` `0x483048` | — |

So sound.md's "parameter frames at `+0x1F4`…" and the voice manager's records belong to `BankInstances` (`+0x6C98`), and `**(sound+0x118)` is `BankInstances`. The pointers: `+0` and `+0x7768` hold `+0x6C98`, `+0x6E70` holds `+0x6C90`, `+0x118` and `+0x5560` hold `+0x7768`.

`sound_construct` (only when most derived) builds the wrapper, `BankInstances` (`banks_construct`) and the `StreamArray` (`streams_construct`), then the audio base (`audio_base_construct`: the crowd `crowd_new`, the music player `music_load_config`, the speech `speech_new`), installs the vtables (copies adjusted on the stack when not most derived, the GCC 2 pattern), then its own state: `+0x5730` = 1.0 (the front end's DJ scalar), `+0x5794` = 1, `+0x581C` = −1, `+0x597C` = 200 and `+0x5980` an 800-byte array (`sound_queue`'s ring, five words an entry), `+0x5FC0`, `+0x5FC8`, `+0x5FDC` = −1, `+0x6284` = 0x17 (no event named), `+0x63D4` = 3, `+0x6C54` = 60, `+0x646C` = −1 (no mix), `+0x6C60` = 1 (the envelope's step, below), `+0x6C88` = 1 (the DJ's intro, once: `sound_take_intro_dj`), `+0x62B0` = the argument (the speaker mode), `+0x603C` = −1, the faders `+0x6394` and the option ramps `+0x63E4` (11 each) 1.0, `+0x63D0`/`+0x63D8` 1.0. Then the master level 10/11 (gp−0x4668), `+0x6470` = 0, `sound_set_preset(0)`, the playlist's section names (`playlist_read_sections`), `playlist_load(+0x60A4)`, `mix_load_config`, the held slots cleared, the driver callback `sound_driver_event` registered (`0x3B5578`, a list at `0x50A4B0`), `takeoff_cue_clear`, the 23 first-time flags `+0x579C`… zeroed, `dj_result_clear(1)`, `speech_set_language(0)`, `SPCH_Init(+0x5560)`, channel 0 from `speech.inf`'s `CHAR` section (`speech_instance`, the mix scalar of category 4, the string at `0x4A2F00`), and bank 13 = `data/audio/audio.big|data\audio\LoadingScreen.bnk` (`sound_load_loading_bank`). `sound_destruct` undoes it: `sound_unload_loading` (the overlay voice stopped at once, then bank slot **0** unloaded, not 13), the callback removed (`0x3B55B0`), `speech_shutdown`, a file handle at `+0x5728` closed (`0x3DE910(h, 100)`; nothing in the range opens it), the queue ring freed, the audio base destroyed, and with flag 2 the virtual bases.

The vtables that hold the sound object's overrides: `0x482FB8` (the voice manager's interface): `+0x08` `sound_timers_tick` (`0x2AB610`), `+0x10` `sound_voices_stop_all`, `+0x18` `sound_voices_stop_callback`, `+0x20` `voices_stop_rider`, `+0x28` `voice_manager_tick`, `+0x30` `sound_listener_place`; `0x483078` (the wrapper's): `+0x08` the destructor, `+0x10` `sound_set_speaker_mode`; `0x483098` (the banks'): `+0x08` the destructor, `+0x10`–`+0x28` the four `banks_*` hooks below; `0x482FF8` (the music interface, `this` −0x118): `+0x08` `music_play_list_sample`, then `music_play_named`, `music_event`, `music_cue`; `0x483048` (the speech interface, −0x5560): `speech_play_stream`, `speech_category_by_name`, `speech_mix_scalar`, `dj_next_line`; `0x483028` (the crowd's): `0x2909E8`, `0x290CF8`.

**The speaker mode** (`sound_set_speaker_mode`, the wrapper's `+0x10`): asks the platform to configure the library (`platform_config` → `sound_library_config` `0x2A8AB8`) and keeps the mode in `+0x62B0` only when that answers 2. `sound_option_to_mode` (`0x289A30`, from gameflow's `0x228318`) maps the options' value to it (1 → 2, 2 → 0, 3 → 3, else 1); `sound_mode_to_option` the reverse; with `+0x62B0` clear the 3D update sends no angles (sound.md).

## Banks (`0x28AF70`–`0x28BC60`)

**A bank slot** (0x60 bytes, 28 of them at `BankInstances+0xACC`, count `+0xAC8`): `+0` its state (0 none, 1 loaded, 2 loading), `+4` the library's bank handle (−1), `+8` its kind (0: the bank is the loaded file's own buffer; 1: a buffer reserved up front; 2: reserved, with a block of SPU memory of its own), `+0xC` that SPU block (−1), `+0x10`/`+0x14` the buffer and its size, `+0x18`/`+0x1C` a ring of slots sharing one reservation, `+0x20` the name (64).

**Loading** (`bank_load(slot, path, align)`, through `banks_load`, which skips a slot already loaded under that name and cancels a pending asynchronous load of it): the slot and every slot in its ring are unloaded; kind 1 reads the file into the reserved buffer (`0x3E1708`, failing quietly); kind 0 loads the whole file (`0x3E15C0`); kind 2 does the same aligned to 0x100 with the slot's SPU block locked as the library's window. The library takes the bank (`0x3B5BE8`): it copies each sample's data to the SPU in 4 KB DMA pieces and answers 7 when there were samples, 8 when the bank lives in EE memory alone, −6 out of memory. On 7 the header alone is kept: kind 2 moves it into the reservation (`0x3B6098`), the others copy it into a new block of its size (`0x3B6078`, the `0x252968` heap) and free the file; on 8 kind 0 keeps the file as the bank; on a failure the file is freed (not kind 1's buffer) and the state stays 0. Then the window is given back and the name kept. `bank_unload` removes the bank from the library (`0x3B5E50`) and, for kind 0, frees the file's buffer.

**Reserving** (`banks_reserve`, from the world banks' load `0x285FD0` for the two stream slots 3 and 0xC): kind 1, and with an SPU size the manager's `+0x24` (`ps2sm_spu_alloc`) gives the slot a block (kind 2). The reserve adds the SPU size to the buffer when the allocator answers −3, which it never does (it answers −1 or −2), so that branch is dead. `bank_resident` (`banks_resident`, from the data area's script banks `0x2832A8` and `0x2869D0`) registers a bank already in memory.

**Asynchronous loads** (the sound memory, `BankInstances`' base, `[gp+0x538]`): four rings of six ints (the slot `+0x18C`, a path slot `+0x19C`, the kind `+0x1AC`, the alignment `+0x1BC`), six 64-byte paths from `+0xC`, a staging buffer `+0x1CC` (size `+0x1D0`, allocated by the world banks' load, `soundmem_staging_alloc`), `+0` the file operation (then the bank handle), `+4` busy. `soundmem_queue` (from `banks_load_async`: the zone bank `zone_bank_load` and the song's loop bank `song_loop_bank_load`) pushes onto all four rings (each one silently dropping the push when full: five at most) and starts the next; `soundmem_start_next`, when idle, marks the slot loading (`bank_async_begin`: unloaded, state 2, its SPU block locked) and reads the file: kind 1 into the slot's buffer (or, with none, a read that allocates), kinds 0 and 2 into the staging buffer. `soundmem_tick` (each `audio_tick_systems`) polls the read (`0x3DF4D0`): done, it hands the data to the library (as above: header kept in the slot's own buffer on 7; on 8 the data copied out of the staging buffer into the slot's buffer and registered from there), finishes the slot (`bank_async_finish`: the window given back, state 1) and starts the next; a read that fails or brings nothing finishes it with state 0. `soundmem_cancel` aborts the slot's read if it is the one under way, else removes its queued entries (rotating the rings once round); `soundmem_abort` closes the read and finishes the slot as failed; `soundmem_flush` aborts until idle (sleeping 2 between tries) and frees the staging buffer (`audio_race_unload`).

**SPU memory** (`PS2SoundManager`, 800 bytes, vtable `0x482F68`; its init `ps2sm_init` makes a 200 KB EE buffer for the library, starts the driver `0x3B4FC8`, configures it, starts the library on the buffer (`0x3B4CA8(buf, 0x32000, 0x80303)`) and takes the free SPU memory's top). 32 blocks of 0x18 bytes (`+0xC`: id, start, end, size, state, next) on a free list (`+0x310`) and a list of holes sorted by address (`+0x318`). `ps2sm_spu_alloc(size)` reuses a hole of exactly that size, else splits a larger hole (the new block takes its top), else takes a block below the top (`+0x30C`) if the library's largest free piece is big enough (−2 while a load holds the window, `+0x31C`; −1 with no room). Freeing (`0x2A8E50`) gives a block at the top back to the library and then any holes now at the top; otherwise it becomes a hole. Lock (`0x2A8F78`) and unlock (`ps2sm_spu_unlock`) set the library's allocation window to the block or back to everything below the top (`0x3B5670`).

## Voices, timers and the platform wrapper

**The voice records' kinds** (`+0`; 64 records of 0xC0 at the voice manager's `+0x8EC`): 0 free, 1 a bank sample (a library voice), 2 a sequence, 3 a stream request (`+0xC` the stream). `voice_ended` asks the library per kind (a sample's end flag `0x3B8608`; a sequence's state 2; a request's state 3; errors count as ended). `voice_record_reap` is true for a free record, and clears one marked to clear when ended (`+0x9C`) once it has. The mark is always set (checked 2026-10-12): `voice_start` copies it from the top frame's `+0x7C` array (the sound object's `+0x254`), which the parameter stack's constructor (`0x2A9078`) defaults to 1 and every frame push in the executable (the 60-odd inlined pushes from `0x285474` to `0x2B5F28`, `seq_push_frame`, `voice_restart`, `sound_emitter_update` on both its paths) sets to 1; nothing stores 0. So a record is free again as soon as its voice has ended, whoever started it. `voice_find(handle, kind)` is the "still playing" test 12 callers use (the queue, the speech's speaker tests, the cue lists, the crowd). `voice_set_level(fade, record, level, stop_after)` is the stop behind `0x2AD318` and the level behind the 3D update: −1 marks the record stopping (`+0x54`, after which nothing more is sent), any other level is held to 0–127; a sample or sequence fades over fade × 100 library units (10 ms each) or is set at once, a stream request sets its stream's volume byte, or stops the stream when stopping. `voices_stop_callback` stops every voice whose callback is a given member-function record (index `+0xAA`; then the vtable offset `+0xAC` for a virtual one, the function word for a plain one): the crowd's clear uses it with the bend `0x4A3098`. `voices_stop_rider` stops a rider's voices (`+0x80`), from the rider's destructor hook (`rider_sound_cancel`, which also cancels the boost marker's timers). `voices_forget_distance` sets every record's last distance to −1 (the resume, `0x29CB98`, so no doppler jump).

**The timer object** (`timer_object_construct`, from the voice manager's constructor; `[gp+0x6A0]`): the parameter stack's base (`0x2A9078`; destructor `pstack_destruct`), `+0x88`–`+0x90` cleared, 48 slots of 0x2C from `+0x98` (`timer_slot_construct`: not running, delay −1). `timer_hook_install` registers `timer_tick_hook` on the library's tick list at the audio system's creation; it calls the object's `+0xC` (`sound_timers_tick`). `timers_clear_all` clears all 48 (`audio_race_leave`, `0x285F28`).

**Timers used as markers.** Several callback records point at functions that do nothing (`0x291158`, `0x296B40`, `0x297158`) or return 1 (`0x298AB0`, the boost's record `0x4A3040`): they are started only to be cancelled (`sound_wind_stop`, `sounds_stop_all`, `sound_boost`, `sound_boost_empty`, `sound_trick_level`). Their firing does nothing.

## Streams (`0x2A9700`–`0x2AAEF0`)

**A stream** (0x84 bytes): `+0` its buffer (`+4` set when the caller owns it), `+8` the library's stream, `+0xC` a volume byte, `+0x10` a pointer to its category scalar, `+0x14` a file path, `+0x74` the open file (a BIG). `stream_construct` takes the parameter stack's top frame: its scalar pointer, its volume × the scalar (0–127, also written back into the frame), a buffer of `0x3B7650(8, 300)` + the extra bytes asked, and opens the library stream (`0x3B7368(frame, 8, 300, buffer, size)`: eight requests queued, 300 ms ahead). Each audio frame `stream_tick` sends volume byte × scalar (truncated, 0–127) to the stream's voice; a stall reset (stop the stream after more than 120 frames) hangs on `+0x80`, which nothing sets but to 0, so it never happens. `stream_queue` (from `speech_play_stream` through `streams_queue`) puts a request on the stream: with a BIG open, the member's offset (`0x3E2830`) added to the asked offset; the library returns the request's id. The status calls (`stream_status`: requests queued, the current one, ms buffered; `stream_request_status`: state 0 waiting, 1 queued, 2 playing, 3 done, with ms played and left) give `stream_ms_left` (the speech's idle test, sound.md's `0x2A9E30`), `stream_is_playing` (`audio_tick`'s duck release and the speech) and the rest. `stream_pause`/`stream_resume` are pitch 0 and 0x1000; `stream_set_azimuth` (`0x3B7AB0`) and `stream_set_pitch` serve `voice_set_azimuth` and the voice pitch for kind-3 records.

**The stream array** (3 slots): the speech's channel 0 opens slot 0 (`streams_open` pushes a default frame with the category scalar, makes the stream, pops), its BIG with `streams_open_file`; `streams_tick` runs each stream's tick in `audio_tick_systems`. Slot 2 is the front end's own stream (`0x2B14A8`, no callers; `streams_create_buffer`). A timer callback `stream_request_drop_timer` (via `0x2B0F70`) removes a request when it fires.

## Small helpers of the sound object

- **Levels**: `options_music_slider`, `options_sfx_slider`, `options_speech_slider` read categories 1, 5 and 4 back as 0–11 (level × 11, truncated; `fe_optsound_set_speakers` and the online options). `sound_category_level` is a category's set level. `sound_category_level_up`/`_down` (±1/11) and `sound_preset_prev`/`_next` (cycling 0–5) have no callers.
- **Views** (`[gp−0x848]` is the game context; its `+0x84` the GameModule, whose `+0x84` is the GameViewMan and `+0xC` the riders' manager): `sound_in_race` (a GameModule exists), `game_context`, `game_module`, `game_riders` (`+0x78` its count, `+0x28` + 4i the riders), `game_backend` (the context's `+0x78`, handed to `be_interface`), `game_view_count`, `game_view_camera`, `0x28AF58` (the GameModule's `+0x10`), `game_rate_60` (60). `sound_view_count` is the view count, 1 without a GameModule. **`sound_view_near_above(m, place)`** (`sound_bump`'s test): true when some view's camera eye is within m metres of the place (squared distance under (100m)², w included in the sum) **and above it** (the eye's z greater than the place's).
- **Hooks**: `sound_driver_event` (the driver's event 3 calls `0x2893A8`, empty); the rider's construct hook `0x289818` (empty), destruct hook `rider_sound_destruct` → `rider_sound_cancel`, anim hook `rider_anim_sound_play`; empty functions called from `wtrig_instances_update` (`0x29B688`), `gamestate_countdown_enter` (`0x29C140`), `slide_slot_tick` (`0x29E288`, twice); `0x2A18F8` returns 1 (`rider_object_restart`, `cues_end`).
- **Triggers on later** (`wtrig_enable_later`): `wtrig_set_enabled(on, delayed)` starts a 250 ms timer whose call (`wtrig_enable_timer`) sets the WorldPainter's triggers on (`+0x334`).
- **The playlist's sections** (`playlist_read_sections`): up to 20 section names of `data/config/playlist.inf` (20 bytes each, `+0x60A4`, count `+0x6234`).
- **Held world sounds** (30 slots of 0x30 at `+0x5A00`, `sound_world_attach`'s): `sound_held_clear` at the build, `sound_held_refresh` each racing audio frame (an instance gone stops its voice and frees the slot; else the place follows the instance's matrix, a part's posed matrix, or the instance's stored place; [held-sound-placement-audit.md](held-sound-placement-audit.md)), `sound_held_stop_all` at the leave.
- `sound_queue_drop_category` (no callers): removes a category's entries from `sound_queue`'s ring, stopping the voices of those flagged (word 4).

## The riders' small sounds

- **Anim markers** (`rider_anim_sound_play`, from `rider_anim_sound` with the marker's id): 0x50 → MAIN slot 0x51, 0x51 → 0x50, 0x52 → 0x52 (`anim_marker_sound_50`/`_51`/`_52`). Each only for a local human rider (`Rider+0x874` and `+0x87C`), volume 127, falloff and cutoff 0 (`+0x240`, `+0x244`; the echo values 100, 0, 90, 50), **mix category 5** (effects), at `Rider+0x110`, heard by the rider's view. Ported (`ride_sound::anim_marker_sound`, 2026-10-12).
- **The stall's start** (`sound_stall_start`, from `state_stall_enter`): a local human only, MAIN 0x61, mix 9 (arcade effects), no position.
- **Slides** (`sound_slide`'s voice): its callback `slide_voice_update` (record `0x4A3068`) finds the slide nearest the focused rider (`+0x6070`, kept by `sound_slide`) each voice frame (`slides_near` into `+0x6050`) and sets the voice's volume `slide_volume` = (100 − d × 0.01) × 1.27 × s × 8.466667, truncated, 0–127 (d the record's `+0x14`, s its `+0x10`; `0x49E4E0`–`0x49E4E8`).
- **Delayed sounds**: `sound_delayed_fire` (record `0x4A3010`: `sound_start` with a delay, `sound_knockout`, `sound_trick_level`, `time_warning_tick`) and `sound_delayed_pitched_fire` (`0x4A3058`, `meter_sounds_tick`) start the sound the timer's arguments describe (scalar pointer, bank, slot, volume, and the pitch for the second) on `[gp+0x58C]`'s bank object, and end.
- `takeoff_cue_set_flag(k, v)`: one of six words at `+0x59E8` (`takeoff_cue`'s retry flags). `grunt_banks_unload`: banks 14 and 15 at the race's unload.

## Music glue and the music player

- **The envelope** (`music_envelope_tick`, in the audio frame) is dead: its active flag `+0x6C58` is only ever stored 0 (the constructor, the tick itself, and an orphan at `0x2895A8` that resets it), and its step `+0x6C60` starts at 1, so it never reaches the fader. Its byte table `+0x6868` and count `+0x6C50` have no writer in the audio code. Had it run: every second frame the table at frame × 60 / `[gp+0x2AF4]+0x2C` would set the music fader to 1.0, or 0.0 for bytes ≥ 30 when `speech_mode_word` (`+0x5738`) is 2.
- `music_mountain_event_end` (`nis_stop`): with `+0x6254` set, `music_game_event(19, 1)`. `music_stop_for_map` (`map_event`): with a mode that takes cues, `music_stop`. `music_overlay_sound_stop(fade)` stops the overlay's sound (`+0x62A8`; from `music_overlay_stop` with 1 s and two gameflow states).
- `music_play_list_sample` (the music interface's `+0x08`; no caller found): plays the next of a record's samples (bank from the record's object `+0x34`, slot its base + an index that cycles over `+0x70`, volume × `+0x8C` × 0.01), with the song's delay parameters, on the music scalar `+0x60A0`. `music_cue_timer` (no references) would cue the music with a timer's argument.
- **Song configurations** (`song_config_construct`, per `music.inf` section): the defaults a section doesn't override: BeatsPerMeasure 4, MeasuresPerBar 2, PhrasesPerBank 4, BeatsPerPhrase 8, PhraseAlign 16, DelayCount 0, DelayFeedback 90, DelayTime 100, DelayLevel 50, Pathlevel 100, Asynclevel 100, BPM 120.0, DUCKTOLOOPS 1, SEDVALUE −1, LOWPASS 0xFFFF, PREVIEW −1, SONGBIG 1, no LOOPDATA.
- **The song** (`song_new`, 0xC4 bytes; `song_destruct` cancels its loop bank's load and closes PATH's two streams): `song_pause`/`song_resume` hold the main stream's voice at pitch 0 / 0x1000 and pause PATH's loop stream (`music_pause`, `music_resume`). Its clock: `song_beat_ms` = 60 / BPM × 1000, `song_bar_ms` = beat × BeatsPerMeasure × MeasuresPerBar, `song_ms_played` and `song_ms_left` (the main stream's current request; not playing: 0, and a bar), `song_ms_to_beat` = beat − fmod(played, beat), `song_beats_played`.
- **Its random picks**, both on the sound object's generator (`sound_rand`, `rand_clock`) and both `divu`: `song_pick_loop` = r % LOOPDATA count (`song_loop_bank_load`, as a song with LOOPDATA starts; every song in `MUSIC.INF` has one, so the pick is 0 but the draw is taken), `song_pick_phrase` = (r % (PhrasesPerBank − 1)) × PhraseAlign (`0x2B4290`, the WorldPainter area's audio tail).
- `song_delay_params` (with `music_play_list_sample` and `0x2BA9C0`): the top frame's effect record (defaults 100, 0, 90, 50) gets DelayTime, DelayCount and DelayFeedback; DelayLevel is never copied.
- `music_set_lookahead`, `music_set_lowpass` and `music_volume_ramp` (a 40 ms timer moving the song's level byte toward a target; its call `0x2B3B48`) have no callers. `playlist_clear` and `playlist_add_index` (64-bit mask `+0x3F8`, count `+0x3E8` up to 64, the five CATEGORY counters `+0x920`…) are the playlist's.

## PATH's platform layer (`0x2ADCD8`–`0x2AF560`)

Read with [sound.md](sound.md)'s *PATH*. 24 stream records (`0x4D3898`, a pointer each) and 24 bank entries (0x28 bytes at `0x4D38F8`: the bank's number, the library handle, the stream, an in-use flag `+0x1C`, an age `+0x24`).
- **Opening** (`pathx_stream_open(name, defaults, n, lookahead, memory, size)`, from `path_stream_open`): a free record at the start of the given memory (`pathx_stream_mem_size`: 0x70 + 12n, plus the library's stream size when it streams, rounded up to 16), n queue entries after it (ids −1), the start record from the defaults or the library's (`0x3B9B70`), the name (11 characters); a lookahead below 1 makes a **bank stream** (`+0x64`), any other opens a library stream (`0x3B7368(start, n, lookahead, …)`), volume `+0x14` = 127. `path_stream_open` passes 150 here for the main stream and 0 for the loops (sound.md, *Open*), so the loop stream is the bank stream whose samples `pathx_queue` plays as voices. Closing (`pathx_stream_close`) closes it, or for a bank stream clears its bank entries.
- **Banks** (`path_stream_bank`): `pathx_bank_set` (−13 with no room), `pathx_bank_remove_oldest` (the stream's lowest age; a negative age always wins), `pathx_bank_remove`.
- **Position** (`pathx_position(slot, &played, &left)`, from `path_beat_info`): for a library stream, each queued request's state: queued ones count their whole length, the current one gives the ms played and left; the stream's library position into `+0xC`; `+0x58` ("wants data") cleared once the queue is full or the current part has more left than buffered. Read in full 2026-10-14: `+0x58` set to 1 on each call, then cleared when the stream's requests (`sstream_status` word 0) reach the slot's queue size (`+0x66`), when any queued request is in state 1 (queued behind, not yet sounding), or when the current one (state 0 or 2) has fewer ms buffered (`sstream_request_status` word 3) than left; a request found gone (state 3) has its id cleared. So the main stream's next segment is scheduled only once the current one's rest is all in the library's buffer, which the reader fills (its timing not modelled: the port's segments are wholly in memory, so it takes yes). For a bank stream, the first entry's voice: left = 10 × its position (`0x3B8628`), played = the sample's length − left. It keeps the **addresses** of the two outputs in `+0x48`/`+0x4C`, and `pathx_status` (from `path_status`) hands those addresses back, not values; `path_status`'s callers use only the node it returns.
- `pathx_wants_data` (`+0x58`), `pathx_library_pos` (`+0xC`), `pathx_volume` (`+0x14`), `pathx_mark_dirty`, `pathx_drop_first` (the first request removed), `pathx_fade(slot, level, ms)` (`0x3B7A00`, or a bank voice's fade in tens of ms), `pathx_pause` (pitch 0, then back to the start record's pitch), `pathx_stop`. `pathx_alloc` (a memory hook, no references), `pathx_free`, `pathx_shutdown` (the library tick and a callback removed).

## Lines

All through `speech_queue` then the library (`[gp+0x1754]`, `sed_handle(1, 0, id)`), as [speech.md](speech.md) describes. "Near" is within 30 m of a listener (`0x288868`, gp+0x600).
- **Riders' script lines** (`rider_script_line`, `rider_script_line_place`, from `rider_script_sounds` `0x123E30`): `rider_line_20d3(speaker, about)` `0x20D3` [the speaker's code, the other's name code, 4]; `rider_line_20d4` `0x20D4` [code, name code]; `rider_place_line` `0x20B9` [code, 1 when first (place code 1), else 2 in a rival challenge or split screen, else 4 when second or third, else 2]. Each needs the speech level on, no replay, the speaker near. `rider_line_20d3` is also `dj_next_line`'s rival line (`+0x5788`), with the riders' manager's second rider speaking about the first by default; `rider_place_line` also comes from the PA's finish (`pa_rider_line`, `pa_finish_line` start a timer `0x4A3080` → `rider_place_line_timer`).
- **The front end's rider lines** (`rider_view_speak` `0x1A0390`): `fe_rider_line_20bc` (not in World Circuit) and `fe_rider_line_20bd`, [the character's speaker code], channel 0 free, refreshing the list's entry.
- **The cue lists' speech** (`cue_speech`, from `cues_keys`'s audio commands): 0 the PA's intro (`pa_line_20c0`: World Circuit, one rider, not game mode 4, no category-0 entry playing) and, unless the player has a song, a race song picked with a 10 ms change timer; 1 `pa_line_20c1`, 2 `pa_line_20c2` [language, the first rider's name code]; 3 `pa_go_line`; 5 `pa_finish_line` (the first rider); 7 `pa_line_20c7` (the winner: in split screen the player with the better place, [language, name code, place code 1/2/4 for places 0–2, 0 else; outside split screen 8 unless the interface 13's `+0x14`]); 8 `dj_line_20c8`; 10 `dj_line_20ca`; 12 `dj_line_20cc(−1)`; 14 `dj_line_20ba`; 15 `pa_line_20bb` [language, the event's code] (also `audio_race_start_sounds` in split screen).
- **The announcer** (speaker 12, arcade speech on, the rider before the finish, not blocked): `arcade_boost_line` `0x20A7` [n] for the focused rider (`rider_speed_boost`, `rider_trick_boost`); `arcade_checkpoint_line` `0x20A9` [n ≠ 0] for the focused rider or n = 1 (`trick_checkpoint`).
- **The DJ's result lines** read: `dj_line_20cc_event` (`0x20CC` [language, event code, 3]), `dj_line_2102`, `dj_line_212e`, `dj_line_212f` (speech.md, *the veto*).
- `speech_stop_for_pktrans` (`gamestate_start_enter`): the stream stopped when the song's tag is `pktrans`. `event_superpipe_like` (the New Race event a superpipe, or game mode 3), `event_type_is_4` (`[0x535612]`). `character_gender_code` (no references): 1 for Moby, Mac, Griff, Nate, Psymon, Viggo, 2 for Kaori, Allegra, Zoe, Elise, 0 in another outfit. `crowd_cheer_when_done` (no references): a timer call that cheers once a library voice is done.

## The crowd's helpers

`crowd_stop_all` (each instance's 15 sources removed, `crowd_instance_clear_sources`, then every voice with the crowd's bend callback stopped), `crowd_clear` (`audio_race_unload`, `crowd_destroy`: the instances destroyed, 400 bytes each, and the three levels' lists freed), `crowd_instance_delete`, the level lists (`crowd_list_construct`, five pointers; `crowd_list_free`; `crowd_list_delete`), `crowd_split_handle` (low byte and the rest). `midibanks_base_construct`/`_destruct` and `midibanks_destruct`: the crowd's `MIDIBANKS` (`[gp+0x58C]`, `mBank` and `mPath`; the sequencer shut down `0x3B93D0`).

## The `.inf` reader (`0x2A7520`–`0x2A7E00`)

One reader for `banks.inf`, `mix.inf`, `playlist.inf`, `crowd.inf`, `speech.inf` and `music.inf` (kept on the caller's stack: `+0` the size, `+4` the text, `+8` the cursor, `+0xC` a token buffer). `inf_open` reads the whole file NUL-terminated (nothing for a missing file). Comments run from `#` or `;` to the line's end, blanks are space, tab, CR and LF. `inf_next_section` scans to the next `[` and returns the name up to `]` (no length limit), `inf_find_section` by name (case-blind), `inf_find_section_like` the first whose name contains the given one or is contained in it. The values: `inf_read_key` (a word), then `inf_get_string`/`_float`/`_int(key, out)`: the token equal to the key (case-blind), then `=`, then a quoted string (`inf_read_quoted`), `%f` or `%d`; `inf_section_end` is true at the text's end or a `[`. `inf_expect` consumes a mismatching character, so a failed `=` leaves the cursor past it.

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x284990` | `sound_construct` | read | Above (*The sound object*). |
| `0x284F38` | `sound_destruct` | read | Above. |
| `0x2851D0` | `sound_set_speaker_mode` | read | The library configured for the mode; kept in `+0x62B0` when it answers 2. |
| `0x285C70` | `sound_voices_stop_all` | read | The voice manager's `+0x10`: `crowd_stop_all`, then all 64 records cleared. |
| `0x285CA8` | `sound_voices_stop_callback` | read | The voice manager's `+0x18`: `voices_stop_callback`. |
| `0x285EF8` | `music_cue_one` | read | No references: `music_cue(1)` through the music interface. |
| `0x287398` | `options_music_slider` | read | Category 1's level × 11, truncated. |
| `0x2873C8` | `options_sfx_slider` | read | Category 5's. |
| `0x2873F8` | `options_speech_slider` | read | Category 4's. |
| `0x287648` | `sound_category_level` | read | `+0x62BC` + 16 × cat (21 callers). |
| `0x2876D8` | `sound_category_level_up` | read | No callers: + 1/11 (gp−0x4630). |
| `0x287708` | `sound_category_level_down` | read | No callers: − 1/11 (gp−0x462C). |
| `0x288930` | `sound_view_near_above` | read | Above (*Small helpers*). |
| `0x288A10` | `sound_view_count` | read | The GameViewMan's count, 1 without a GameModule. |
| `0x2890C0` | `sound_preset_prev` | read | No callers: preset − 1, wrapping to 5. |
| `0x2890F0` | `sound_preset_next` | read | No callers: preset + 1, wrapping to 0. |
| `0x289128` | `wtrig_enable_later` | read | A 250 ms timer (record `0x4A2F98`). |
| `0x289170` | `wtrig_enable_timer` | read | Its call: the triggers on; ends. |
| `0x289198` | `playlist_read_sections` | read | Above. |
| `0x2893B0` | `music_envelope_tick` | read | Dead in effect (*Music glue*). |
| `0x289378` | `sound_driver_event` | read | The driver's callback: event 3 → `0x2893A8`. |
| `0x2893A8` | — | read | Empty. |
| `0x289818` | — | read | The rider's construct hook: empty. |
| `0x289820` | `rider_sound_destruct` | read | → `rider_sound_cancel`. |
| `0x289840` | `rider_anim_sound_play` | read | Markers 0x50–0x52 to their players. |
| `0x289A30` | `sound_option_to_mode` | read | 1 → 2, 2 → 0, 3 → 3, else 1. |
| `0x289A88` | `sound_mode_to_option` | read | 0 → 2, 1 → 0, 2 → 1, 3 → 3, else 0. |
| `0x289AE8` | `sound_speaker_option` | read | Of `+0x62B0` (`fe_optsound_fill`). |
| `0x289B18` | `soundmem_abort` | read | Above (*Asynchronous loads*). |
| `0x289D80` | `soundmem_construct` | read | Four rings of six; `[gp+0x538]`. |
| `0x289E70` | `soundmem_destruct` | read | Flushed, rings freed. |
| `0x289F10` | `soundmem_staging_alloc` | read | The staging buffer (`0x285FD0`). |
| `0x289F58` | `soundmem_flush` | read | Aborts until idle; staging freed. |
| `0x289FC0` | `soundmem_start_next` | read | Above. |
| `0x28A280` | `soundmem_queue` | read | Above. |
| `0x28A450` | `soundmem_cancel` | read | Above. |
| `0x28A820` | `soundmem_tick` | read | Above. |
| `0x28AE18` | `soundmem_head_buffer` | read | No references: the head slot's buffer. |
| `0x28AED8` | `sound_in_race` | read | A GameModule exists (`[[gp−0x848]+0x84]`). |
| `0x28AEE8` | `game_context` | read | `[gp−0x848]`. |
| `0x28AEF0` | `game_module` | read | Its `+0x84`. |
| `0x28AF00` | `game_riders` | read | The GameModule's `+0xC` (51 callers). |
| `0x28AF10` | `game_backend` | read | The context's `+0x78`. |
| `0x28AF20` | `game_view_count` | read | The GameViewMan's `+0x10`. |
| `0x28AF38` | `game_view_camera` | read | Its camera i (`+4` + 4i). |
| `0x28AF68` | `game_rate_60` | read | Returns 60. |
| `0x28AF70` | `bank_construct` | read | A bank slot: none, handle −1, slot −1. |
| `0x28AFA0` | `bank_delete` | read | Unloaded, unlinked, released. |
| `0x28AFF8` | `bank_unload_ring` | read | Every other slot of the ring unloaded. |
| `0x28B048` | `bank_load` | read | Above (*Banks*). |
| `0x28B250` | `bank_unload` | read | Above. |
| `0x28B2B0` | `bank_reserve` | read | Above. |
| `0x28B378` | `bank_release` | read | Unloaded; the SPU block and buffer freed. |
| `0x28B3F0` | `bank_link` | read | Into a ring, sharing its reservation. |
| `0x28B458` | `bank_unlink` | read | Out of the ring, reservation forgotten. |
| `0x28B4B0` | `bank_resident` | read | A bank in memory registered. |
| `0x28B508` | `bank_forget` | read | Removed from the library, nothing freed. |
| `0x28B558` | `bank_is_loaded_as` | read | Loaded under that name. |
| `0x28B5A0` | `bank_async_begin` | read | Unloaded, state 2, SPU block locked. |
| `0x28B600` | `bank_buffer` | read | Kind 0: a new buffer of the size; the buffer. |
| `0x28B650` | `bank_size` | read | `+0x14`. |
| `0x28B658` | `bank_async_finish` | read | Window back; handle; state 1, or 0 when failed; name. |
| `0x28B6E0` | `banks_construct` | read | `BankInstances` (`[gp+0x53C]`). |
| `0x28B838` | `banks_destruct` | read | Slots, voice manager, sound memory. |
| `0x28B980` | `banks_load` | read | Slot i by path. |
| `0x28BA10` | `banks_unload` | read | Slot i. |
| `0x28BA38` | `banks_load_async` | read | Slot i queued. |
| `0x28BAD0` | `banks_reserve` | read | Slot i. |
| `0x28BB08` | `banks_release` | read | Slot i (`audio_race_unload`). |
| `0x28BB30` | `banks_link` | read | No callers. |
| `0x28BB60` | `banks_unlink` | read | No callers. |
| `0x28BB88` | `banks_resident` | read | Slot i. |
| `0x28BBB8` | `banks_forget` | read | Slot i. |
| `0x28BBE0` | `banks_async_begin` | read | Hook `+0x10`. |
| `0x28BC08` | `banks_buffer` | read | Hook `+0x18`. |
| `0x28BC38` | `banks_size` | read | Hook `+0x20`. |
| `0x28BC60` | — | read | Hook `+0x28`: `bank_async_finish` on slot i (not a Ghidra function). |
| `0x28C158` | `music_play_list_sample` | read | Above (*Music glue*). |
| `0x28E238` | `music_cue_timer` | read | No references. |
| `0x28E5B0` | `music_mountain_event_end` | read, ported | Above (`Music::mountain_event_end`). |
| `0x28F248` | `music_stop_for_map` | read | Above. |
| `0x28F428` | `sound_load_loading_bank` | read | Bank 13. |
| `0x28F458` | `sound_unload_loading` | read | Overlay voice stopped; bank 0 unloaded. |
| `0x28F7C0` | `music_overlay_sound_stop` | read | `+0x62A8` stopped with the fade. |
| `0x28FA28` | `midibanks_base_construct` | read | `[gp+0x58C]`; `mBank`, `mPath`. |
| `0x28FBC8` | `midibanks_base_destruct` | read | Their arrays freed. |
| `0x28FD40` | `sound_delayed_fire` | read | Above (*The riders' small sounds*). |
| `0x290080` | `sound_delayed_pitched_fire` | read | Above. |
| `0x291158`, `0x296B40`, `0x297158`, `0x298AB0` | — | read | Marker callbacks (`0x4A3018`, `0x4A3048`, `0x4A3050`, `0x4A3040`): empty, the last returns 1. Not Ghidra functions. |
| `0x292810` | `rider_sound_cancel` | read | The rider's voices stopped, the boost marker's timers cancelled. |
| `0x2945A8` | `takeoff_cue_set_flag` | read | Above. |
| `0x2959F0` | `sound_queue_drop_category` | read | No callers. |
| `0x297C98` | `sound_held_clear` | read | Above. |
| `0x297CC8` | `sound_held_refresh` | read | Above. |
| `0x297DD8` | `sound_held_stop_all` | read | Above. |
| `0x29B688` | — | read | Empty (`wtrig_instances_update`). |
| `0x29B690` | `anim_marker_sound_51` | read | MAIN 0x50. |
| `0x29BA20` | `anim_marker_sound_50` | read | MAIN 0x51. |
| `0x29BDB0` | `anim_marker_sound_52` | read | MAIN 0x52. |
| `0x29C140` | — | read | Empty (`gamestate_countdown_enter`). |
| `0x29D970` | `sound_stall_start` | read | MAIN 0x61. |
| `0x29E160` | `slide_volume` | read | Above. |
| `0x29E1C8` | `slide_voice_update` | read | Above. |
| `0x29E288` | — | read | Empty (`slide_slot_tick`). |
| `0x29EDB0` | `speech_mode_word` | read | (k): k = 0 → `+0x5738`, else −1. |
| `0x29F308` | `grunt_banks_unload` | read | Banks 14, 15. |
| `0x2A0E60` | `rider_line_20d3` | read | Above (*Lines*). |
| `0x2A0FA8` | `rider_line_20d4` | read | Above. |
| `0x2A10B0` | `rider_place_line_timer` | read | Timer call: the rider (index in the timer, else the first) → `rider_place_line`; ends. |
| `0x2A1128` | `rider_place_line` | read | Above. |
| `0x2A13D8` | `fe_rider_line_20bc` | read | Above. |
| `0x2A14A0` | `fe_rider_line_20bd` | read | Above. |
| `0x2A1700` | `cue_speech` | read, ported | Above (`Speech::cue_speech`; command 0's song `Music::cue_speech_song`). |
| `0x2A1880` | `rider_script_line_place` | read | Kind 2 → `rider_place_line`. |
| `0x2A18B0` | `rider_script_line` | read | Kind 0 → `rider_line_20d3`, 1 → `rider_line_20d4`. |
| `0x2A18F8` | — | read | Returns 1. |
| `0x2A1CC8` | `character_gender_code` | read | Above. |
| `0x2A21D8` | `dj_line_20cc_event` | read | Above. |
| `0x2A2660` | `dj_line_2102` | read | [language, the first rider's name code, the New Race event's peak]. |
| `0x2A2A18` | `dj_line_212e` | read | [language, the event's code]. |
| `0x2A2AC8` | `dj_line_212f` | read | [language, the event's code]. |
| `0x2A2EE8` | `pa_line_20c0` | read | Above. |
| `0x2A2FD8` | `pa_line_20c1` | read | Above. |
| `0x2A3080` | `pa_line_20c2` | read | Above. |
| `0x2A3588` | `pa_line_20c7` | read | Above. |
| `0x2A3708` | `pa_line_20bb` | read | Above. |
| `0x2A37C8` | `crowd_cheer_when_done` | read | Above. |
| `0x2A3840` | `arcade_boost_line` | read | Above. |
| `0x2A3A10` | `arcade_checkpoint_line` | read | Above. |
| `0x2A3F00` | `event_superpipe_like` | read | Above (`audio_race_restart_event`, `music_air_tick`). |
| `0x2A3FB8` | `event_type_is_4` | read | `[0x535612]` = 4 (`sound_place_change`). |
| `0x2A4790` | — | read | Timer call `0x4A3088`: `+0x5818` cleared; ends (sound.md). Not a Ghidra function. |
| `0x2A4890` | `speech_stop_for_pktrans` | read | Above. |
| `0x2A48D0` | `crowd_list_construct` | read | Above. |
| `0x2A4908` | `crowd_list_delete` | read | Above. |
| `0x2A4A20` | `crowd_list_free` | read | Above. |
| `0x2A4B60` | `crowd_instance_delete` | read | Sequence stopped, sources removed. |
| `0x2A6158` | `crowd_instance_clear_sources` | read | (fade, instance): each live source of 15 removed. |
| `0x2A6C60` | `crowd_clear` | read | Above. |
| `0x2A6FE8` | `crowd_split_handle` | read | Low byte, the rest (arithmetic shift). |
| `0x2A7440` | `crowd_stop_all` | read | Above. |
| `0x2A7520` | `inf_open` | read | Above (*The `.inf` reader*). |
| `0x2A75B8` | `inf_close` | read | The text freed. |
| `0x2A7608` | `inf_next_char` | read | — |
| `0x2A7620` | `inf_skip_blank` | read | Blanks and comments; true at the end or a `[`. |
| `0x2A76F0` | `inf_skip_comment` | read | — |
| `0x2A7748` | `inf_skip_empty_sections` | read | (`playlist_load`, the speech's config `0x2AFDB0`). |
| `0x2A77B8` | `inf_skip_line` | read | — |
| `0x2A7830` | `inf_next_section` | read | — |
| `0x2A7920` | `inf_find_section` | read | — |
| `0x2A7990` | `inf_find_section_like` | read | — |
| `0x2A7A18` | `inf_read_quoted` | read | — |
| `0x2A7AC8` | `inf_read_key` | read | — |
| `0x2A7B88` | `inf_read_float_token` | read | — |
| `0x2A7BD0` | `inf_read_int_token` | read | — |
| `0x2A7C18` | `inf_expect` | read | 0 matched, 1 a mismatch. |
| `0x2A7CB8` | `inf_section_end` | read | — |
| `0x2A7D20` | `inf_get_string` | read | — |
| `0x2A7D98` | `inf_get_float` | read | — |
| `0x2A7E00` | `inf_get_int` | read | — |
| `0x2A8000` | `midibanks_destruct` | read | Above. |
| `0x2A8948` | `ps2sm_construct` | read | Vtable `0x482F68`; lists empty. |
| `0x2A8978` | `ps2sm_delete` | read | — |
| `0x2A89D8` | `ps2sm_init` | read | Above (*SPU memory*). |
| `0x2A8C78` | `ps2sm_shutdown` | read | Window reset, driver stopped (`0x3B4E70`), buffer freed. |
| `0x2A8CC8` | `ps2sm_new` | read | 800 bytes. |
| `0x2A8D00` | `ps2sm_spu_alloc` | read | Above. |
| `0x2A8E50` | — | read | The manager's `+0x2C`: a block freed (*SPU memory*). Not a Ghidra function. |
| `0x2A8F78` | — | read | The manager's `+0x34`: the window set to a block, locked. Not a Ghidra function. |
| `0x2A8FB0` | `ps2sm_spu_unlock` | read | Above. |
| `0x2A8FE0` | `ps2sm_block_take` | read | A block off the free list. |
| `0x2A9020` | `ps2sm_block_give_back` | read | The top moves down to its end; window reset unless locked. |
| `0x2A94E8` | `pstack_destruct` | read | The parameter stack's arrays freed. |
| `0x2A9700` | `stream_construct` | read | Above (*Streams*). |
| `0x2A9928` | `stream_construct_buffer` | read | With the caller's buffer (leaves `+0x74`–`+0x80` unset). |
| `0x2A9B18` | `stream_delete` | read | Library stream closed, buffer and file freed. |
| `0x2A9BA0` | `stream_open_file` | read | A BIG opened (`0x3E1A18`). |
| `0x2A9C00` | `stream_set_azimuth` | read | `0x3B7AB0`. |
| `0x2A9C58` | `stream_set_volume` | read | `+0xC`. |
| `0x2A9C60` | `stream_set_pitch` | read | `0x3B7B08`. |
| `0x2A9CA8` | `stream_tick` | read | Above. |
| `0x2A9D48` | `stream_status` | read | `0x3B7698`. |
| `0x2A9D90` | `stream_request_status` | read | `0x3B7790` of the current request. |
| `0x2A9DE8` | `stream_ms_played` | read | No callers. |
| `0x2A9E30` | `stream_ms_left` | read | — |
| `0x2A9E78` | `stream_buffered_at_least` | read | — |
| `0x2A9EB0` | `stream_is_queued` | read | State 1. |
| `0x2A9EE0` | `stream_is_playing` | read | State 2. |
| `0x2A9F10` | `stream_drop_current` | read | `0x3B78D0`. |
| `0x2A9F38` | `stream_current_request` | read | −1 with none. |
| `0x2A9F68` | `stream_drop_request` | read | — |
| `0x2A9F88` | `stream_ms_total` | read | Played + left. |
| `0x2A9FD8` | `stream_pause` | read | Pitch 0. |
| `0x2AA010` | `stream_resume` | read | Pitch 0x1000. |
| `0x2AA048` | `stream_queue` | read | Above. |
| `0x2AA0C0` | `stream_queue_named` | read | The BIG's member by name. |
| `0x2AA130` | `stream_stop` | read | `0x3B7448`: voice stopped, requests dropped. |
| `0x2AA150` | `stream_queued_count` | read | — |
| `0x2AA170` | `stream_set_param_fa` | read | `0x3B7C30`: the stream's `+0xFA` and its voice (`0x3B8388`). |
| `0x2AA1B8` | `streams_construct` | read | `StreamArray`. |
| `0x2AA370` | `streams_destruct` | read | — |
| `0x2AA518` | `streams_create` | read | — |
| `0x2AA598` | `streams_create_buffer` | read | — |
| `0x2AA638` | `streams_open` | read | — |
| `0x2AA8C0` | `streams_open_file` | read | — |
| `0x2AA8F8` | `streams_delete` | read | — |
| `0x2AA950` | `streams_tick` | read | — |
| `0x2AA9C0` | `streams_pause_all` | read | No callers. |
| `0x2AAA30` | `streams_resume_all` | read | No callers. |
| `0x2AAAA0` | `streams_queue` | read | −1 for an empty slot. |
| `0x2AAAE8` | `streams_queue_named` | read | No callers. |
| `0x2AAB30` | `streams_queued_count` | read | — |
| `0x2AAB68` | `streams_stop` | read | — |
| `0x2AABA0` | `streams_ms_left` | read | 0 for a negative or empty slot. |
| `0x2AABE8` | `streams_ms_total` | read | No callers. |
| `0x2AAC30` | `streams_buffered_at_least` | read | No callers. |
| `0x2AAC68` | `streams_is_queued` | read | No callers. |
| `0x2AACA0` | `streams_request_done` | read | No callers. |
| `0x2AACF8` | `streams_request_playing` | read | No callers. |
| `0x2AAD50` | `streams_is_playing` | read | — |
| `0x2AAD88` | `streams_drop_current` | read | No callers. |
| `0x2AADC0` | `streams_drop_request` | read | No callers. |
| `0x2AADF8` | `streams_set_scalar` | read | `+0x10`. |
| `0x2AAE18` | `streams_set_volume` | read | No callers. |
| `0x2AAE50` | `streams_handle` | read | The library stream. |
| `0x2AAE78` | `streams_current_request` | read | — |
| `0x2AAEB0` | `streams_get` | read | — |
| `0x2AAEC8` | `stream_request_drop_timer` | read | Timer call: the request removed; ends. |
| `0x2AAEF0` | `streams_set_param_fa` | read | No callers. |
| `0x2AAF28` | `audio_base_construct` | read | Above. |
| `0x2AB1A0` | `audio_base_destruct` | read | Speech, music player, crowd. |
| `0x2AB740` | `voice_record_delete` | read | — |
| `0x2AB768` | `voice_ended` | read | Above (*Voices*). |
| `0x2AB8A8` | `voice_record_reap` | read | Above. |
| `0x2ABA10` | `voice_src_sample` | read | A start descriptor: bank, slot (`sound_start`). |
| `0x2ABA20` | `voice_src_stream` | read | Stream slot, name, offset (`speech_play_stream`). |
| `0x2ABA60` | `voice_src_sequence` | read | (`0x2A83E0`). |
| `0x2AC8A8` | `voice_set_level` | read | Above. |
| `0x2ACB68` | `voice_manager_destruct` | read | Records, timer object. |
| `0x2AD080` | `voice_stop_by_handle` | read | No callers. |
| `0x2AD0C0` | `voice_stop_index` | read | Record k cleared. |
| `0x2AD0E8` | `voices_stop_all` | read | All 64. |
| `0x2AD138` | `voices_stop_callback` | read | Above. |
| `0x2AD200` | `voices_stop_rider` | read | Above. |
| `0x2AD278` | `voice_find` | read | Above. |
| `0x2AD458` | `voices_count_flagged` | read | No callers: live records with `+8`. |
| `0x2AD4D0` | `voices_count_live` | read | No callers. |
| `0x2AD538` | `voices_forget_distance` | read | Above. |
| `0x2AD570` | `timer_slot_construct` | read | — |
| `0x2AD588` | `timer_slot_delete` | read | — |
| `0x2AD6B8` | `timer_halt` | read | `+0` cleared (from `0x2AD668`). |
| `0x2AD6C0` | `timer_tick_hook` | read | Above. |
| `0x2AD6F0` | `timer_object_construct` | read | Above. |
| `0x2AD918` | `timer_hook_install` | read | `snd_tick_add(0x2AD6C0)`. |
| `0x2AD958` | `timer_find_free` | read | The n-th free slot, −1. |
| `0x2ADAC8` | `timers_clear_all` | read | — |
| `0x2ADBB0` | `platform_construct` | read | The wrapper (`[gp+0x6A4]`) and its manager, initialised. |
| `0x2ADC10` | `platform_destruct` | read | Manager shut down and freed. |
| `0x2ADCA8` | `platform_config` | read | The manager's `+0x14`. |
| `0x2ADCD8` | `pathx_stream_record` | read | `0x4D3898`[i]. |
| `0x2ADCF0` | `pathx_alloc` | read | No references. |
| `0x2ADD28` | `pathx_free` | read | — |
| `0x2ADE28` | `pathx_shutdown` | read | — |
| `0x2ADE60` | `pathx_record_init` | read | — |
| `0x2ADEB0` | `pathx_record_unregister` | read | — |
| `0x2ADEE0` | `pathx_free_slot` | read | — |
| `0x2ADF18` | `pathx_bank_init` | read | — |
| `0x2ADF58` | `pathx_bank_find` | read | −8 none. |
| `0x2ADFC0` | `pathx_bank_set` | read | — |
| `0x2AE050` | `pathx_bank_remove` | read | — |
| `0x2AE0D0` | `pathx_bank_remove_oldest` | read | — |
| `0x2AE1A0` | `pathx_stream_mem_size` | read | — |
| `0x2AE1E8` | `pathx_stream_open` | read | Above (*PATH's platform layer*). |
| `0x2AE3B8` | `pathx_stream_close` | read | — |
| `0x2AE490` | `pathx_stream_set_28` | read | A library stream's `+0x28`/`+0x2C` (`0x3D2BF8`). |
| `0x2AE720` | `pathx_drop_first` | read | — |
| `0x2AE760` | `pathx_ms_queued` | read | No callers: `+0x50`. |
| `0x2AE868` | `pathx_entry_ms` | read | No callers (reads a null record for an empty slot). |
| `0x2AE8F8` | `pathx_wants_data` | read | — |
| `0x2AE950` | `pathx_mark_dirty` | read | — |
| `0x2AE980` | `pathx_position` | read | Above. |
| `0x2AF018` | `pathx_status` | read | Above. |
| `0x2AF150` | `pathx_library_pos` | read | — |
| `0x2AF1A8` | `pathx_volume` | read | `+0x14`. |
| `0x2AF1D8` | `pathx_field_10` | read | `+0x10`. |
| `0x2AF330` | `pathx_fade` | read | — |
| `0x2AF4C8` | `pathx_pause` | read | — |
| `0x2AF560` | `pathx_stop` | read | — |
| `0x2B1150` | `speech_queue_clear` | read | The ten entries' in-use words (`speech_new`). |
| `0x2B1798` | `music_stream2_stop` | read | No callers: stream slot 2 stopped. |
| `0x2B17C0` | `song_config_construct` | read | Above. |
| `0x2B1890` | `song_config_delete` | read | — |
| `0x2B18C0` | `song_new` | read | — |
| `0x2B1CA0` | `song_destruct` | read | — |
| `0x2B1D40` | `song_pause` | read | — |
| `0x2B1D98` | `song_resume` | read | — |
| `0x2B21B0` | `song_main_stream` | read | — |
| `0x2B21E8` | `song_pick_loop` | read | — |
| `0x2B2228` | `song_pick_phrase` | read | — |
| `0x2B22A0` | `song_stream_status` | read | — |
| `0x2B22F0` | `song_request_status` | read | — |
| `0x2B2328` | `song_ms_played` | read | — |
| `0x2B2368` | `song_ms_left` | read | — |
| `0x2B23B8` | `song_beat_ms` | read | — |
| `0x2B23E0` | `song_bar_ms` | read | — |
| `0x2B2420` | `song_ms_left_2` | read | No callers. |
| `0x2B2440` | `song_ms_to_beat` | read | — |
| `0x2B24A0` | `song_beats_played` | read | — |
| `0x2B24E8` | `song_loops_ready` | read | No callers. |
| `0x2B2578` | `song_delay_params` | read | — |
| `0x2B30C0` | `music_player_destruct` | read | — |
| `0x2B3988` | `music_set_lookahead` | read | No callers. |
| `0x2B3A00` | `music_set_lowpass` | read | No callers. |
| `0x2B3AA8` | `music_volume_ramp` | read | No callers. |
| `0x2B3B48` | — | read | Its timer call (record `0x4A31E8`): a step toward the target; 0 again, 1 at the target. Not a Ghidra function. |
| `0x2B3BD8` | `playlist_clear` | read | — |
| `0x2B3D10` | `playlist_add_index` | read | — |

## Corrections to other docs

- sound.md, *What they are*: the anim-marker sounds are **category 5** (effects), not 4 (`sound_mix_scalar(5)` in all three players).
- sound.md, *The audio frame* step 6: `music_envelope_tick`'s table "written in the render area by `0x375580`" is another object's `+0x6C50` (`gfx_init`'s store); the envelope never runs (its flag is only stored 0).
- sound.md, *The timers*: the sound object's `+0x6C98` is `BankInstances`; the voice manager is at its `+0x1D8` (`**(sound+0x118)+0x1D8`), and the timer object and the parameter stack are the voice manager's bases at that same address, not an object held at its `+0x1D8`.
- sound.md, *Other code*: `0x289D80`–`0x28BC00` names `0x28BA10` "unloads" and `0x28BB08` "unloads a stream": `0x28BB08` releases a slot's reservation (any bank slot, not only streams).
- sound.md, table: `0x2AD278` is a find (the record or 0), used as a "playing" test.
- sound.md, *Open*: `0x2AE1E8`'s fourth argument (150 or 0) is the library stream's lookahead in ms, and 0 makes the stream a bank stream; its sixth is the memory's size. It and `0x2AE980` are read here.

## For the port

- **`song_pick_loop` draws `rand_clock`** when a song with LOOPDATA starts (`song_loop_bank_load`), even though every song has one LOOPDATA and the pick is 0: ported (`ssx3_audio::music::Music::play`). `song_pick_phrase` draws only from `music_beat_timer_start` (`0x2B4290`), whose timers nothing starts ([worldpainter-2.md](worldpainter-2.md)), so the port has no draw for it. Both are `divu`.
- **Anim-marker sounds** (MAIN 0x50–0x52, category 5, a local human rider, at the rider) are not ported (the clips' markers aren't read; deviations.md, *Speech*). **The stall's start** (MAIN 0x61, category 9, a local human, no position) is ported in `audio/ride_sound.rs` (2026-10-12).
- **`rider_line_20d3`** (the rival line, `+0x5788`): [the second rider's speaker code, the first rider's name code, 4], the speaker within 30 m; and `rider_place_line` after the PA's finish line (a timer, `0x4A3080`): both ported (`Speech::rider_line_20d3`, `Speech::rider_place_line`, `timer::Call::PlaceLine`, 2026-10-12).
- **The announcer's boost and checkpoint lines** (`0x20A7`, `0x20A9`): ported (`Speech::boost_line` from the boost pads; `Speech::checkpoint_line`, asked for by `trick_checkpoint`'s port, `Tricks::checkpoint` → `TrickSound::Checkpoint`, from `rider_checkpoint`'s, 2026-10-12).
- `sound_bump` (`0x2981B0`) needs both `0x288868` (within 100 m) and `sound_view_near_above` (within 100 m **and** the camera eye higher than the knocked rider); ported in `audio/ride_sound.rs` (`Listeners::near_above`, 2026-10-12).
- The music envelope is dead in the game; the port is right not to have it.
- `song_delay_params` never applies DelayLevel; if PATH's delay is ported, its level stays at the frame's default 50.
- Bank loading, SPU memory and the asynchronous loader are the platform's; the port's Bevy loading replaces them. What the player could notice: a zone bank or loop bank whose load is still under way is not playable (state 2) until the next ticks, and an asynchronous load queued behind five others is silently dropped.

## Left

Nothing in the range is left skimmed. Open: who calls the music interface's `+0x08` (`music_play_list_sample`, perhaps PATH's sample events through `0x2BA9C0`'s area); what the file at `+0x5728` is (only closed); the library calls named here only by use (`0x3B7368`, `0x3B7428`, `0x3B7650`, `0x3B7A68`, `0x3B8210`, `0x3B8388`, `0x3B8628`, `0x3B61C0`).
