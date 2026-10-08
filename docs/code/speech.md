# Speech

How a voice line gets from the game's events to the speakers: the riders' lines and grunts, the announcer, the DJ and the PA. The game asks EA's speech library (`0x3D5FE8`–`0x3DB520`) for an event with argument words; the library queues the request, picks a rule and a line per part when channel 0's stream falls idle, and hands the parts back through a callback that streams them. Read 2026-10-08; the speech's first notes are in [sound.md](sound.md), *Speech*, which this replaces in detail. The data is in [formats/speech.md](../formats/speech.md). Ported in `ssx3_audio::sed` (the library), `ssx3_audio::speech` (the game's side) and `ssx3-game`'s `speech.rs` (the stream).

## The library

**Its state** (`.bss` from `0x44FB90`): the game's per-part callback (`0x44FB90`, `0x2AF5D0`), four callbacks the game never installs (a query answerer `0x44FB94`, a per-column notifier `0x44FB98`, a request filter `0x44FB9C`, a fallback `0x44FBA0`: their setters `0x3D6490`, `0x3D64B8`, `0x3D64D8` have no callers); eight database registrations (`0x44FBB8`, pointer and channel); per channel the requests waiting (`0x44FBF8`), the last request queued (`0x44FC18`) and the last that wasn't a follow-up (`0x44FC38`); sixteen request slots (`0x44FC5C`, 0x60 bytes: `+0` the clock when queued, `+4` its sequence in that clock tick, `+6` in use, `+7` the channel, `+8` a follow-up, `+0xA` the next follow-up, `+0xC` the event, `+0x10` twenty words: the handle and the arguments); per channel the last event played and how many times in a row (`0x450260`, 8 bytes); per channel a mode (`0x4502A0`, always 0: its setter `0x3D7CA8` has no callers); the weight scales (`0x4502E0`: 1, 4, 16 … 16384, data); the resolution waiting to play (`0x450300` its channel, `+4` its event count (8 at most), `+8` its part count; parts at `0x45030C`, 8 bytes: header, sub, line; events at `0x45048C`, 0x5C bytes: event, rule, rule index, the request); the generator (`0x450770`, six words) and its history (`0x450788`, 32 × (value, tag), cursor gp+0x1780). gp+0x174C/+0x1750 the loaded headers (an array of 500, `0x3D67B0`) and their count; gp+0x1754 the request function (`0x3D7240`); gp+0x1758 1 (a header's play-once lines are crossed out); gp+0x175C the seed; gp+0x1760 a rate (`0x3D62C8(0x5622, 0x10, 1)`); gp+0x1764 a clock offset (0); gp+0x1768/+0x176C the last request's clock and sequence; gp+0x1770/+0x1774 re-entry guards.

**The clock** (`0x3DB4F0`) is a function pointer the game sets at `SPCH_Init` (`0x44FBB0` = `0x3E4A80`): the timer interrupt's count, 60 a second (`timer_install(60)`, [main.md](main.md)). Event ages are in those ticks.

**Asking** (the function at gp+0x1754, `0x3D7240(handle, count, words…)` → `0x3D6F68`): the handle is `0x3D7B58(1, 0, id)`. The event is found through the database whose key bytes match the handle's (`0x3D6C60`). Unless the event is a follow-up (flag 0x20, none on the disc), a draw below 100 (`0x3DB110`, untagged) above the event's chance refuses it; the slot (`0x3D6DF0`): the first free one, else the first request (of any channel, not a follow-up) older than its event's limit (freed), else the first of this channel's whose event's priority is no higher (dropped); none refuses. The request is stamped with the clock and its sequence within that clock tick, counted as waiting, and becomes the channel's last.

**Resolving** (`0x3D7A18(channel)`, which the game calls when its stream is about to fall idle): with requests waiting, the best one (`0x3D75A0` → `0x3D72B0`): of the channel's own, the highest event priority, then the newest (least age, then latest sequence); on the way every request past its event's limit is freed. When the channel's last event has a follow-up list (flag 0x10) a request for one of those goes first if any (the disc's one list names no event, so never). The pick purges the channel's older requests unless their event keeps them (flag 0x04, `0x3D78A8`), the waiting resolution is cleared (`0x3D9590`), the request is evaluated (with its follow-up chain), and freed whatever came of it. True if lines now wait.

**Evaluating** (`0x3D9B00`): refused when the channel's last event is this one and it has played as often in a row as its repeat limit allows. The queries go to the answerer (none installed: every answer unknown, which the rules' gates then ignore, `0x3DAD58`, `0x3DAF08`). **The rule order** (`0x3D8800`): a draw below the weights' total (untagged), walking the weights to the rule it lands in, which is taken and its weight zeroed, until none is left; then the rules of no weight in order. For each rule in that order: a draw below 100 against the rule's chance; its masks against the conditions' argument words (`0x3D9A20`, a zero mask passes); then **the parts** (`0x3D8BD8`): a rule of more than 12 parts, of the wrong channel mode or failing its gate gives nothing; each part's header by id (`0x3D68A0`, kind 0; kind 1 by id and sub-id `0x3D6908`; kind 2 a set, `0x3D6848`), a missing header failing the rule; its candidates (`0x3D8418`): a column reading an argument whose header mask shares no bit with that word gives none; else every line that fits (`0x3D8118`: each column's attribute must be one the column allows and, if it reads an argument, a bit of that word) and isn't in the header's history, or failing any, the one that played longest ago; none fails the rule. **The picks** (`0x3D9108`): each part's line among its candidates by a draw tagged with the header's index (so the same header avoids its recent picks; rules with flag words shuffle and search combinations instead, `0x3D8F10`, none on the disc). The resolution is kept for the channel (`0x3D9618`; one channel's at a time, eight events at most) and the evaluation ends.

**Playing** (`0x3D7B90(channel)`, the game's next idle frame): the waiting resolution, or one made on the spot, goes to `0x3D9728`: for each event, each part (`0x3D9380`) goes to the game's callback with the line's place in its `.dat` (`0x3DB388`: offset to the next line's) and the request's handle, then into the header's history (`0x3D6A38`: a ring of the header's `+6` length); the first event counts toward the channel's run of it. The resolution is cleared.

**The generator** (`0x3DB020`): six words; each addition carries into the next, the sixth counts and, wrapping, steps the others. Seeded (`0x3DB2E0`) as the game's `rand` is but with the seed's low half doubled into the high (x0 = s + (s << 16) + 0xF22D0E56, then the same constants), the history emptied. **A draw below n** (`0x3DB110(n, tag)`): ((word >> 16) × n) >> 16. Untagged, one draw. Tagged: a first draw is made and thrown away; then draws until one isn't among the tag's last min(n / 2, 10) values in the history (scanning at most 33 entries back), at most 32 tries keeping the one found furthest back; that value goes into the history with the tag, but **the last draw is returned**, which differs only when all 32 tries collided. The seed is the sound object's generator (`rand_clock`) at `SPCH_Init`: the lines picked differ from boot to boot.

## The game's side

**The speech object** (the sound object's `+0x5560`, built by `0x2B0520`; its interface the vtable `0x483048` at `+0x1BC`, i.e. sound `+0x571C`): `+4` two channel slots (only channel 0 is ever made), `+0xC`/`+0x10` a callback for the current part and its channel, `+0x18` the anti-repeat list. `SPCH_Init` (`0x2B0A08`) starts the library with the seed and the callback, its memory, and the clock. `speech_set_language` (`0x29EAB8`) and the sound object's constructor make channel 0 (`0x2B0B88` → `0x2AF790`) from `speech.inf`'s section `CHAR` (`0x2AFDB0`: `BASEPATH` → `headers.big` with its database registered for the channel, `0x2AFA68`, then the language's `langhead.big`, headers only; each member a `SpeechBank`, `0x2AF688`: its header added to the library, `0x3D6540`, and its path and base name kept).

**The anti-repeat list** (`speech_queue`, `0x2B1180(falloff, speech, channel, event, rider, speaker, callback, refresh)`): ten entries (in use, life, channel, event, rider, speaker, falloff, callback). A live entry for the same channel and event refuses (with `refresh`, it lives anew and says yes); else the first free entry takes it for 180 audio frames (`speech_queue_tick`, `0x2B1448`, at the end of `speech_tick`). Every line function asks it first, then the library. **The speaker** is the voice's `+0x80`: a rider's character slot (`0x123128`), 10 the DJ, 11 the PA, 12 the announcer; it also picks category 4's sub-scalar (`sound_mix_scalar(4, slot)`). **The falloff** is stored as a float; every caller passes 0.

**Channel 0's tick** (`speech_channel_tick`, `0x2AF9B0`, from `speech_tick` each audio frame): with the stream busy (`speech_channel_idle` `0x2AFFB8`: idle when nothing is queued, or when sounding with less than 500 ms left) the flag `+0x900` is set. Idle with the flag clear: the library plays (`0x3D7B90`), flag set. Idle with it set: the DJ's next line (the interface's `+0x24`, `dj_next_line`) and the library resolves (`0x3D7A18`), clearing the flag if lines wait. So a line is resolved one idle frame and streamed the next. `0x2B1480` resolves at once (the DJ's timers, Go).

**A part** (the callback `0x2AF5D0` → `0x2B0C70` → `0x2B0200`): the bank is looked up on the channel, then the list entry for the channel and the part's event (`0x2B1248`); with none the part isn't played. The entry gives the speaker: its rider's position (the interface's `+0x2C`), whether it is a local human (the interface's `+0x44`), its view, the speaker value and falloff. The segment's category by the bank's name (`speech_category_by_name`, `0x29EC08`: `DJ_` 2 (11 outside a race), `PA_` 3, `Arcade` 10, else 4: `Char_Silence_500` is a rider's). On an idle stream the category's scalar is applied at once (`speech_mix_scalar`, `0x29ED28`, which ducks for the DJ: `mix_duck(0.9999, 0.65)`) and the segment starts (`speech_play_stream`, `0x285220`); otherwise it is queued behind and a timer (`0x2B0F90`, `0x2B1070`) applies the scalar when it comes up. `speech_play_stream`: a voice for the segment at volume 127, priority 3, at the speaker's position, falloff and cutoff the asked falloff, or with none 29.998 m (gp−0x4664) for a local human speaker and 100 m for anyone else; the speaker value at `+0x238`.

**Stopping and asking**: `speech_stop` (`0x2B0ED8`) stops the stream; `speech_channel_free` (`0x2B0B50`) is the idle test; `speech_is_riders` (`0x2A0DE8`) whether the voice sounding has a speaker value; `speech_cut_rider` (`0x2A0D50`) stops the stream if so.

## The lines

All need their category's level on (`rider_speech_allowed` and the others, `0x29EDC8`…), no replay playing (`sound_game_blocked`). "The gate" below: the rider before the finish (`Rider+0x470` < 0) and either a local human (the interface's `+0x4C` clear and `+0x87C` set) or the focused rider (`sound_focus_rider(−1)`). "Near": within 30 m of a listener (`0x288868` with gp+0x600 = 30.0). The speaker code (`0x29EFD8`) is a bit per character (Moby 4, Kaori 0x10, Allegra 0x200, Mac 2, Zoe 0x20, Griff 0x100, Elise 1, Nate 0x40, Psymon 8, Viggo 0x80), 0 for another outfit (`0x123168` ≠ 0), which no rule matches. The peak is `event_peak` (`0x2A1B48`, its table at `0x482980`: 1, 2 or 4 by the event's kind). Arguments in brackets.

- **Takeoff** (`speech_takeoff_line`, `0x29F9F0`, from `takeoff_cue` `0x2943A0`): not in events of kinds 14–16, the gate, at least 4.000256 s of predicted air (the predictor's `+0x98`; gp−0x4578), channel 0 free, near: `0x2084` / `0x2083` / `0x2091` by peak 1 / 2 / else [code, 3]. `takeoff_cue` runs at your takeoff sound; with the predictor still searching (its `+0xAC` not 1 or 3) it sets your retry flag (`0x2945A8`), retried each audio frame while racing (`takeoff_cue_retry` `0x2944D8`).
- **Reaction** (`speech_reaction_line`, `0x29FCA8`, from `rider_reaction` as kinds 1 and 2 start, right after their anim): the gate, near (no free channel needed): a cheer `0x2082` / `0x209A` / `0x209C`, an Uber `0x2090` / `0x209B` / `0x209D` [code].
- **Crash leave** (`speech_crash_leave_line`, `0x2A0000`, from `state_crash_leave` on even game ticks, for any rider): the gate, channel 0 free, near: `0x2088` / `0x20A0` / `0x20A1` [code, 1 in free riding (kinds 17–21, `0x2A3CB8`) or game mode 4, else 3].
- **Bump** (`speech_bump_line`, `0x2A0B98(sound, rider, stumble)`, from `rider_bump` when its caller's flag is set: `rider_hit_wall` and `rider_instance_push` (a massless part) pass 1, `rider_knock` 0): after the wobble's anim, the gate, channel 0 free, near: a grunt (kind 2), then, for the stumble (anims 0x3A/0x3C, from the side, slow into it but fast; the other wobbles pass 0) and a local human rider, `0x2077` [code].
- **Press** (`speech_press_line`, `0x2A1288`, from `press_depth` each step while the press's hold `+0x274`, before the step moves it, is over 0.8 (gp−0x761C)): local or the focus (no finish test), channel 0 free, near: `0x20B8` [code]; the list keeps it to one in 180 frames.
- **Knocks** (`speech_knock_lines`, `0x2A0758(sound, knocker, knocked, bump, crash)`, from the four rivalry events: a bump's wobble (1, 0), a bump's crash (1, 1), a punch's wobble (0, 0), a punch's crash (0, 1)): no NIS playing (`[gp−0x84C]+0x550` = 2), both riders in the normal outfit and before the finish, one local or focused: the knocked grunts (kind 0, forced). Then only for a punch that wobbled: channel 0 free, either near; by the mood (`speech_rivalry_mood`, `0x2A1548`: 2 with exactly two riders (the riders manager's `+0x78`), both local, or an aggression (`ai_aggression`) of 2 or more either way, else the relation `0x155B20` (0 friend → 0, 1 → 1, else 2)): 2 the knocked `0x208F`, 1 `0x207E`, both then the knocker `0x208A`; 0 the knocked `0x2078` and the knocker `0x208E` [code, 3].
- **Passes** (`speech_pass_lines`, `0x2A0288(sound, passer, passed)`, from `sound_place_change` `0x299B50` for a local or focused rider while racing (GameModule `+0x214` = 4), in game mode 0 (`[0x535610]`) or `0x2A3FB8`, with two riders or more: a place gained → (rider, the one now behind); lost → (the one now ahead, rider); `rider_places` passes both neighbours in the new order): no NIS, not blocked, normal outfits, more than 599 ticks since Go (the riders manager's tick − `+0x582C`), both before the finish, one local or focused, channel 0 free, both near the same listener, and the passer's velocity less the passed's along the passed rider's line direction (`Rider+0x4CC`, an angle: its cos and sin, `0x31B918`) between 670.56 and 1,788.16 cm/s (15 and 40 mph; the first reading called it a gap in cm), the second argument 2 from 1,341.12 (30 mph), else 1. Mood 2: the passer `0x2081` [code, 1|2], the passed `0x207F` [code, 1|2]; else the passer `0x2080` [code, 1|2, the passed's name code | 0x1000] and the passed `0x207D` [code, 1|2]. The name code (`0x2A1A70` → `0x2A1AC8`, table `0x482950`) is the speaker code with Nate's and Viggo's swapped (Nate 0x80, Viggo 0x40), 0x1000 for another outfit.
- **The announcer** (category 10 by its banks' names, speaker 12, no position): `arcade_level_line` (`0x2A3928`, `0x20A8`: the focused rider, before the finish unless the argument is 2; from `sound_trick_level` `0x299360` as your trick level's timer starts: 16 at level 10, 4 below 5, else 8; and `0x29D608`, not read), `arcade_effect_line` (`0x2A3BE0`, `0x2145`, from `sound_rider_effect` kind 2 at multipliers 2, 3, 5, 10 → 1, 2, 4, 8), `arcade_trick_line` (`0x2A3B08`, `0x2133`: 1 from `sound_trick_sequence_end` `0x29B158` when the level was below 4 and the gain puts it at 4–8, 2 from `trick_level_max_tick` at level 10, 8 from `sound_trick_piece_end`); the last two only need the rider before the finish.

**The DJ at Go** (`sound_go` `0x29C4D8`, after its cue, when no category-0 queue entry plays): in Quick Play and split screen (`[0x535611]` 1, 2) `dj_go_lines` (`0x2A2E98`): the welcome `dj_line_20e5(0, 0)` (`0x2A2418`: with `dj_allowed`, the stream stopped (`speech_stop`), then `0x20E5` [language, 1 if a else 2, 2 if b else 1], speaker 10), resolved at once (`speech_resolve_now`), and the song's flag (`+0x5774`) with its SEDVALUE (`+0x5778`, `music_current_sedvalue` `0x2B4630`). In World Circuit the PA's Go line when the event runner's `+0x98` is set, and the song's flag by the event's kind. `dj_next_line` (`0x2A40E0`) then plays the song (`dj_line_song` `0x2A2588`: `0x20CF` [language, 3, bit v of the third word for a SEDVALUE v below 100, of the fourth for v − 100; none for 999 or a negative]) when channel 0 next falls idle. `dj_race_intro` (`0x2A47A0`, the race's enter) does nothing outside World Circuit. The language (`speech_language_code`) is 1 for English. A DJ segment ducks the rest as it comes up (`speech_mix_scalar`): `mix_duck` (`0x287C28`) fades kind 0's mask (`mix_duck_mask` `0x2848C8`: 0x173, the music, effects, ambient, board, impact and arcade-effect categories) to 0.6499994 over 0.9999025 s (gp−0x4580, gp−0x4584) unless a duck is on; `audio_tick` lets it go (`mix_duck(0.5, 1, 3)`: the mask back to 1 over 0.5 s) once the speech stream (stream 0) has been seen sounding and has stopped. `mix_fade` (`0x287738`) sets the mask's faders at once with no time, else moves one shared value (`+0x63D0`, 1 at first) toward the level by (level − value) / time × 1/60 an audio frame (`mix_fade_tick` `0x287970`, which copies it into the mask's faders and stops at the level); the duck's state: `+0x63D4` its kind (3 at first and once released), `+0x63D8` its level, `+0x63DC` on, `+0x63E0` the stream seen sounding.

**Grunts** (`sound_grunt`, `0x29F388(sound, rider, kind, force)`; from `rider_crash` as a crash starts (0), `crash_phase_ground` at the get-up after a rolling tumble (category 0x1C, 1), the knocks (0, forced), `speech_bump_line` (2), `rider_time_limit` `0x125228`): bank sounds, not the library. A rider that isn't a local human, unforced, is skipped while channel 0 speaks with its character; none past the finish or while a category-3 queue entry plays (the last grunt's, 50 frames); the grunt cuts its character's line (`speech_cut_rider`). The bank (`grunt_bank` `0x29F348`): 14 for player index 0 (your character's `GRNT_<x>.BNK`), else 15 (`GRNT_AI.BNK`). Bank 14: kind 1 a draw of the sound object's generator (`0x2ADC88`) (r & 0x7FFF) × 3 / 0x7FFF, kind 0 the same + 3, kind 2 the next of 0–5 in turn (`+0x5734`). Bank 15: the character's slot (`grunt_character_slot` `0x29F0A0`: the character for the normal outfit, 6 for variants 14, 16, 21, else 7) × 2, + 1 for kind 1. The volume (`grunt_volume`, `0x290968`): curve table 3 (`0x445510`: 500, 1,000, 1,500, 2,000, 2,500 cm/s → 60, 75, 90, 100, 127) of the speed, truncated, 0–127. Mix 4 with the character's sub-scalar; falloff and cutoff 29.998 m (gp−0x457C) for a local human, 100 m otherwise; at the rider; queued as category 3 for 50 frames.

## The port

`ssx3_audio::sed::Library` is the library as the disc's data drives it: the queue, its ages and priorities, the purge and the keep flag, the follow-up list, the repeat limit, the rule order, the masks, the columns, the history rings and the tagged draws; the generator exact. Rule flag words, global bytes, part kinds 1–2, headers' sets and play-once lines, channel modes and the never-installed callbacks are refused rather than followed (none is on the disc; `ssx3_formats::speech`'s disc test checks). `ssx3_audio::speech::Speech` is the game's side: the anti-repeat list, channel 0's tick, the part callback with its category and falloff, and the lines above that the port's race raises: takeoff, reaction, crash leave, the announcer's trick level, the DJ's at Go (with the duck, `ssx3_audio::mix::Mix::duck`), the press and the bump (a wobble begun other than by a knock) lines, the knock and pass lines (their mood through a hook, `ssx3-game` `speech.rs` `mood`, to be wired to `Race::relations`); the grunts' choice is `ssx3_ride::sound::grunt`. Not yet: the announcer's effect and trick lines (the trick code's events), the DJ's other lines (timers, zones, banter), the PA, the crowd. `ssx3-game`'s `speech.rs` plays channel 0's stream as a deck of segments back to back (the WAVs `ssx3-extract audio` writes), each heard by the 3D update on its speaker at its category's scalar, and the grunts as bank voices. Its choices and what's left are in [deviations.md](../deviations.md).

## Open

- The stream's calls into the driver (`0x2AAB30` its state, `0x2AAD50` sounding, `0x2AABA0` → `0x2A9E30` → `0x3B7790` the time left): the port takes the time left as all that is queued.
- The knock and pass lines' mood: `ai_aggression` and the relation `0x155B20` read the career records (`0x4A66A8` + character × 0xF88 + profile × 0x9B50; at `+0xBC1` + other × 3 the relation, aggression and points), which master ports as `ssx3_ride::rivals::Relations`; the port's `mood` (`ssx3-game` `speech.rs`) is the hook to wire to it, the relation byte (`0x155B20`) beside the aggression.
- `sed_search_combos` (`0x3D8F10`) and `0x3D89A8`: the picks for rules with flag words (none on the disc).
- `0x3D67A8`, `0x3D67B0`, `0x3D67F0`: the header table's memory and removal (skimmed).
- The DJ's lines other than Go's (the timers `dj_timer_fired`, the zones, the game events, the banter), the PA, `0x29D608`'s announcer line, the crowd (`crowd_tick`'s MIDI sequences).

## Functions

| Address | Name | Status | What it does |
|---|---|---|---|
| `0x3D5FE8` | `sed_register_db` | read | A database (`+0` must be 0x0C03) for a channel: refused when its key is taken, else the first free of eight; every database of the channel has its global bytes (`+0x12` of them, none on the disc) set to 0xFF. |
| `0x3D6210` | `sed_register` | read | `sed_register_db` for a channel below 8. |
| `0x3D62B8` | `sed_clock_slot` | read | The clock's function pointer's record (`0x44FBA8`). |
| `0x3D62C8` | — | read | A rate from (n, m, mode): n × m / 8, then ÷ 10 in mode 1, × 2 / 7 in mode 2 (`SPCH_Init`'s (0x5622, 16, 1): 4,410). gp+0x1760. |
| `0x3D6348` | `sed_shutdown` | read | Clears the state when started. |
| `0x3D6390` | `sed_init` | read | The callback, seed (`0x3DB2E0`), rate; the request function at gp+0x1754; the playlist, slots, history, registrations and played runs cleared; gp+0x1748 the started mark 0x1789A34. |
| `0x3D6490`, `0x3D64B8`, `0x3D64D8` | — | read | Setters for the query/notify callbacks, the fallback and the filter; no callers. |
| `0x3D64F8` | — | read | Played runs cleared. |
| `0x3D6540` | `sed_add_header` | read | A header into the first free entry (its history must be fresh); a play-once header gets a slice of its lines enabled by the seed. |
| `0x3D67A8`, `0x3D67B0`, `0x3D67F0` | — | skim | The header table's size; its memory; a header removed. |
| `0x3D6848` | `sed_header_has_set` | read | Kind 2: the argument is below the header's set count (not 0xFFFF). |
| `0x3D6880`, `0x3D6890` | — | read | The header table cleared. |
| `0x3D68A0`, `0x3D6908` | `sed_header_by_id`, `sed_header_by_sub` | read | A header's index by id; by id and sub-id. |
| `0x3D6980` | `sed_line_recency` | read | How recently a line played (its place back from the history's cursor, 0 not there). |
| `0x3D6A38` | `sed_line_remember` | read | A line into the header's history ring. |
| `0x3D6C60` | `sed_find_event` | read | The event a handle names, through the database whose key bytes match. |
| `0x3D6D28` | `sed_queue_clear` | read | The per-channel counts and last slots (−1), the sixteen slots (channel 0xFF, words zeroed), the last request's clock and sequence. |
| `0x3D6AD0`, `0x3D6B88` | — | unread | Called only by `0x3D6710`, which nothing calls. |
| `0x3D6DF0` | `sed_slot_alloc` | read | A slot for a request (free, stale, or a no-higher priority one of the channel's). |
| `0x3D6F68` | `sed_say` | read | Asking (above). |
| `0x3D7240` | `sed_say_args` | read | The request function at gp+0x1754: the handle and `count` words into a record for `sed_say`. |
| `0x3D72B0` | `sed_best_request` | read | The channel's best request; stale ones freed. |
| `0x3D75A0` | `sed_pick_request` | read | The best, the last event's follow-ups first. |
| `0x3D7788` | `sed_slot_free` | read | A request and its follow-up chain freed. |
| `0x3D78A8` | `sed_purge_older` | read | The channel's older requests freed unless kept (flag 0x04); a newer one of chance 100 sets `0x44FC58` (unread by anyone). |
| `0x3D7A18` | `sed_resolve` | read | Resolving (above). |
| `0x3D7B58` | `sed_handle` | read | (a, b, id) → a << 24 \| b << 16 \| id. |
| `0x3D7B90` | `sed_poll` | read | The waiting resolution, or one made now, played. |
| `0x3D7C00`, `0x3D7CC0`, `0x3D7CE0` | — | read | Variants of resolve-and-play for a channel or channel 0; no callers in the game. |
| `0x3D7CA8` | — | read | Sets a channel's mode; no callers. |
| `0x3D7D40`, `0x3D7E00`, `0x3D7E80`, `0x3D7F08` | — | read | Through a handle's database: its channel; its `+0x14`; its `+9`; its global bytes. |
| `0x3D7FB0`, `0x3D7FF0`, `0x3D8050`, `0x3D8080`, `0x3D8090` | — | read | Small helpers: an event by id in a database; a database by key; whether a channel has a last request; a pair cleared; an id in a list. |
| `0x3D80E8` | — | read | Calls the filter (never set). |
| `0x3D8118` | `sed_line_fits` | read | A line's attributes against a part's columns. |
| `0x3D82D0` | `sed_line_allowed` | read | A line within the count, in the part's set (kind 2), and not crossed out (play-once headers). |
| `0x3D8418` | `sed_candidates` | read | A part's candidate lines. |
| `0x3D8800` | `sed_rule_order` | read | The weighted order of the rules. |
| `0x3D89A8` | — | unread | Called by `0x3D8F10` (the flag-word search). |
| `0x3D8BD8` | `sed_build_parts` | read | A rule's parts with their headers and candidates (200 passes while flag words settle). |
| `0x3D8F10` | `sed_search_combos` | partly read | The picks for rules with flag words (a search over the shuffled candidates); none on the disc. |
| `0x3D9108` | `sed_pick_lines` | read | Each part's line by a tagged draw (or the shuffle and search). |
| `0x3D9380` | `sed_play_parts` | read | Each part to the game's callback with its place, then into the history; returns the total size × 100 / the rate. |
| `0x3D9590` | `sed_pending_clear` | read | The waiting resolution cleared. |
| `0x3D9618` | `sed_pending_add` | read | A resolved event kept for its channel. |
| `0x3D9728` | `sed_play` | read | The waiting resolution played; the channel's run counted. |
| `0x3D9A20` | `sed_rule_masks` | read | A rule's masks against the conditions' argument words. |
| `0x3D9B00` | `sed_evaluate` | read | An event resolved (above). |
| `0x3D9EF8`, `0x3D9F10`, `0x3D9F18`, `0x3D9F40` | — | read | A database's key bytes; the clock offset; a weight; whether a resolution waits for a channel. |
| `0x3D9F68` | `sed_evaluate_with_fallback` | read | `sed_evaluate`, then the fallback callback (never set). |
| `0x3DA460`, `0x3DA998`, `0x3D6710` | — | unread | No callers. |
| `0x3DAB90` | — | read | The per-column notifier (never set). |
| `0x3DAD58` | `sed_ask_queries` | read | The queries put to the answerer (never set: all unknown). |
| `0x3DAF08` | `sed_rule_gate` | read | A rule's gate against the answers. |
| `0x3DAF30`, `0x3DAF90` | — | read | An event's query entry; whether a rule's parts name a header. |
| `0x3DB020` | `sed_rand_next` | read | The generator. |
| `0x3DB110` | `sed_rand_below` | read | A draw below n, tagged or not. |
| `0x3DB2E0` | `sed_rand_seed` | read | Seeding. |
| `0x3DB388`, `0x3DB4C8` | `sed_line_place` | read | A line's offset, size and attributes; an empty record. |
| `0x3DB4F0` | `sed_clock` | read | The clock through its pointer (`0x3E4A80`: the timer interrupt count). |
| `0x2AF5D0` | `speech_part_callback` | read | The library's callback: `0x2B0C70` unless draining (gp+0x6E4). |
| `0x2AF608`, `0x2AF628`, `0x2AF688` | `speechbank_new`, `speechbank_delete`, `speechbank_load` | read | A `SpeechBank` (0x4C bytes: the header's index, the path, the base name, the data). |
| `0x2AF780` | — | read | A bank's header index is this one. |
| `0x2AF790`, `0x2AF860` | `speech_channel_new`, `speech_channel_delete` | read | Channel 0x904 bytes: `+0` index, `+4` stream, `+0xCC` databases, `+0xF0` bank count, `+0xF4` banks, `+0x8C4`/`+0x8C8`, `+0x8CC` speaker position, `+0x8D0` speaker value, `+0x8F4` falloff, `+0x8F8` local, `+0x8FC` view, `+0x900` the flag. |
| `0x2AF9B0` | `speech_channel_tick` | read | Above. |
| `0x2AFA38` | `speech_channel_resolve` | read | `0x3D7A18`, the flag cleared if lines wait. |
| `0x2AFA68`, `0x2AFDB0` | `speech_load_big`, `speech_load_section` | read | A BIG's database and headers; a `speech.inf` section. |
| `0x2AFFB8` | `speech_channel_idle` | read | Above. |
| `0x2B0048`, `0x2B04E8`, `0x2B0510`, `0x2B0518` | — | read | The stream stopped; playing; setters. |
| `0x2B0070`, `0x2B00E0` | `speech_add_bank`, `speech_bank_language` | read | A bank onto the channel; a name's language by its suffix (`_eng` 1, `_frn` 2, `_grm` 3, `_spn` 4, else 0). |
| `0x2B0200` | `speech_queue_part` | read | A part streamed or queued (above). |
| `0x2B0520`, `0x2B0810` | `speech_new`, `speech_delete` | read | The speech object (the BIG names, the channel slots, the list cleared `0x2B1150`). |
| `0x2B0A08`, `0x2B0AC8` | `SPCH_Init`, `speech_shutdown` | read | Above; the channels deleted, the library shut. |
| `0x2B0B88`, `0x2B0C38` | `speech_instance`, `speech_channel_load` | read | A channel made; loaded from a section. |
| `0x2B0C70` | `speech_dispatch_part` | read | A part to the first channel that takes it, then the current callback. |
| `0x2B0D10`, `0x2B0D48`, `0x2B0F10`, `0x2B0F48`, `0x2B0F70` | — | read | Channel helpers: setters, playing, its stream, the stream's mix. |
| `0x2B0D80`, `0x2B0E50` | `speech_say_now`, `speech_drain` | read | Plays with a given speaker now; drains waiting lines without playing them. |
| `0x2B0F90`, `0x2B1070` | `speech_part_timer`, `speech_part_wait` | read | Timers applying a queued part's mix scalar when it comes up. |
| `0x2B1248` | `speech_entry_speaker` | read | The list entry's speaker onto the channel. |
| `0x2B14A8` | — | skim | A front-end stream start; no callers in the code. |
| `0x29EC08`, `0x29ED28` | `speech_category_by_name`, `speech_mix_scalar` | read | Above. |
| `0x2A2418`, `0x2A2588`, `0x2A2E98`, `0x2A40E0`, `0x2A47A0`, `0x29EE00` | `dj_line_20e5`, `dj_line_song`, `dj_go_lines`, `dj_next_line`, `dj_race_intro`, `dj_allowed` | read | Above. |
| `0x287738`, `0x287970`, `0x287C28`, `0x2848C8` | `mix_fade`, `mix_fade_tick`, `mix_duck`, `mix_duck_mask` | read | Above. |
| `0x2B4630` | `music_current_sedvalue` | read | The current song's SEDVALUE (its config's `+0x98`). |
| `0x29EFD8`, `0x29F058` | `speech_speaker_code`, `speech_rider_code` | read | Above. |
| `0x2A1A70`, `0x2A1AC8` | `speech_name_code`, — | read | Above. |
| `0x2A1B48` | `event_peak` | read | Above. |
| `0x2A3CB8`, `0x2A3D00`, `0x2A3D58` | `event_is_free_ride`, — | read | Event kinds 17–21; the tests by kind (17–21, 14–16). |
| `0x2943A0`, `0x2944D8` | `takeoff_cue`, `takeoff_cue_retry` | read | Above. |
| `0x29F0A0`, `0x29F348`, `0x29F388`, `0x290968` | `grunt_character_slot`, `grunt_bank`, `sound_grunt`, `grunt_volume` | read | Above. |
| `0x29F9F0`, `0x29FCA8`, `0x2A0000`, `0x2A0B98`, `0x2A0758`, `0x2A0288`, `0x2A1548` | the line functions | read | Above. |
| `0x2A3928`, `0x2A3BE0`, `0x2A3B08` | the announcer's | read | Above. |
| `0x299360`, `0x29B158` | `sound_trick_level`, `sound_trick_sequence_end` | read | Above (MAIN 107 after 400 ms; MAIN 103). |
| `0x299B50` | `sound_place_change` | read | Above. |
| `0x12E690` | `state_crash_leave` | read | Above. |
