# Delayed riding sound timers (2026-10-10)

Source: PAL `SLES_516.97`. Re-read `timer_tick` (`0x2AB550`),
`sound_timers_tick` (`0x2AB610`), `timer_sound` (`0x2AD9C8`), `timer_init`
(`0x2AD5B0`), its delay setter (`0x2AD698`), the driver's wrapper
(`0x2AD6C0`), `audio_pause` (`0x289898`) and pause/resume helpers
(`0x29CB50`, `0x29CB98`). Rechecked the relevant starts in
`sound_knockout` (`0x298A28`), `sound_trick_level` (`0x299360`) and
`meter_sounds_tick` (`0x29A868`). Existing catalogue entries are in
[sound.md](sound.md). No Ghidra renames.

The driver registers a callback which dispatches the sound object's timer
vtable entry independently of the drawn/audio frame. Unless the timer
object is held, that entry advances its count and visits its 48 slots in
order. A running timer subtracts **10 integer milliseconds**, then calls
its callback when the remainder is **strictly below 5**. A callback returning
zero reloads by adding the original delay to the remainder; a nonzero
return clears the timer. A timer started in a later slot can run in the
same pass. Initialization copies the delay to both delay and remainder.

The three riding sound starts pass integer delays: meter tenth MAIN 101
at 150 ms, level-up MAIN 107 at 400 ms, knockout MAIN 114 at 250 ms.
The first two still start at their existing HUD/message/audio callback
sites; the knockout still starts for the human puncher's crashing hit.
Their one-shot callbacks do not create another riding timer. Music and
speech callbacks, reloads, echo timers and the shared 48-slot allocation
are outside this change.

The port previously subtracted floating-point audio-frame time from these
three timers and fired at zero or below. It now keeps integer remainders,
counts the 100-Hz driver's passes from 60-Hz fixed ticks, and applies the
source's subtraction and strict boundary in each pass. All starts for that
fixed tick are queued before those passes; due one-shots are dispatched
before the optional 50-Hz audio-frame work. Delays therefore continue on
a fixed tick that has no audio frame. The driver's fractional phase is
kept through race sound restarts while the pending timers are cleared as
before.

`audio_pause` calls `voices_pause_all`, which sets the timer object's held
word; the resume helper clears it. `ov_pause_setup` (`0x1F81B0`) calls
`audio_pause`, and the pause menu keeps game-state kind 2 pushed through
its dialogs. `GameHud::audio_paused` distinguishes that hold from the
pre-race game-state hold. The timer phase continues while held, but passes
are discarded rather than counted against pending timers after resume.
This only holds delayed counters; the existing broader gap in pausing
playing audio remains. (2026-10-10: what `voices_pause_all` and the resume
do to the voice records is now in [sound.md](sound.md), *Pause*: pitch 0
and volume 0 on each live record, the sequences paused in the library; on
resume pitch 0x1000, the sequences resumed, every distance −1. Nothing in
the sound code reads the manager's paused word `+0x8E8`, so what the audio
frame's callbacks and 3D update send during the pause decides what is
heard; with the port's audio frame stopped through the pause, that is not
yet modelled.)

The port's 100-Hz passes remain aligned to its 60-Hz fixed ticks, rather
than the original independent driver thread. These riding timers and the
music/speech timers still do not share the original global 48-slot list,
and mix gain is obtained at dispatch through the existing port mixer.
Those remaining service/order gaps prevent a claim of exact asynchronous
timestamps or cross-subsystem slot order.

All ten pure sound tests and ride-library clippy pass. The tests check
100 passes in 60 ticks, the 15/25/40-pass delays, remainder 5 versus 4,
and holding without accumulating overdue passes. A game regression starts
the 150-ms meter delay after four fixed ticks and checks that its fifteenth
driver pass fires at tick 13, which has no 50-Hz audio frame. Game compilation
was stopped during the cold dependency build; the coordinating agent runs
the all-target game clippy and tests using its existing main-checkout build.
No live PCSX2 comparison was performed.

## The shared table and the pause (2026-10-10, second pass)

The timers are now the game's one table (`ssx3_audio::timer::Timers`, held
by `audio::SoundTimers`): 48 slots, the first free one for every start
(`timer_sound`), the music's three calls and the riding one-shots in the
same slots, a call able to start a timer in a later slot that runs in the
same pass, a pass count and the hold. `Music` no longer keeps timers of its
own: `Music::zone` and `Music::change_song` start theirs in the table, and
`Music::timer_call` makes a music call when the pass reaches it. The passes
run in `race_music` on every game tick (the race's wait included: the
driver thread doesn't stop for it), 100 a second; the riding one-shots due
play after the tick's passes. A race left clears the table (`0x2ADAC8`); the
port's reset of its riding sounds cancels only the riding delays.

The hold is `voices_pause_all`'s (`0x29CB50`, voice manager `+0x26C` = the
timer object's `+0x94`), set as the pause menu opens and cleared by
`voices_resume_all` (`0x29CB98`) in the first audio frame after it closes,
not the game-state word: [sound.md](sound.md), *Pause*. A held pass neither
counts nor ticks; the driver's phase goes on.

Left: the passes stay aligned to the 60 Hz ticks (one or two a tick), not
the driver thread's own clock; the music's change timer's look at the song
(`song_path_status`) is at the pass's place in the tick.

## The library's clock (2026-10-11)

The "driver's tick list" is the library's (`snd_tick_add` `0x3B5460`: the
list at `0x50A46C`, its count `0x50A45F`). Each library tick (`0x3B5140`)
runs `0x3C1F88`, then the list in order (the timers' `0x2AD6C0`, the
sequencer's tick), then every voice's tick; the library's service
(`0x3C14F8`) runs the ticks it owes at each wake (`0x3B5090(94)`). So the
timers, the crowd's sequences and the voices step on one clock: 100 ticks a
second in 94 wakes of one tick, six of them two.

Ported: `ssx3_audio::timer::Clock` counts the 94 wakes off the 60 Hz ticks
and runs `snd::Pacer` at each (one to three library ticks a game tick); it
is ticked once per game tick in `audio::frame_tick`, before the race's
systems, and both the timers' passes (`race_music`) and the sequencer's
ticks (`world_sound`, the library's tick count) take it. The passes for a
held table are still dropped.

Since 2026-10-14 the ticks run on the mixer's thread at the passes' own
moments, with the voices' (`ssx3-game`'s `audio/library.rs`, *The library's
thread* in [sound.md](sound.md)); `timer::Clock` counts them off the game's
ticks only in tests. Left: the wakes' phase against the game's timer (a
PCSX2 read, `0x50A4A8` against the tick count).
