# Finish sound audit (2026-10-10)

Source: PAL `SLES_516.97`. Re-read `audio_rider_finish` (`0x286BC8`),
its sole caller `rider_finish` (`0x125108`), and the message-10 part of
`trick_hud_tick` (`0x117FE0`) alongside `sound_trick_loop_start`
(`0x29AE08`). Also confirmed the stops at `0x29B0E8` (zero fade,
local-human guard) and `0x296B48` (0.75-second fade, rider's stored voice).
These functions already have catalogue entries in
[sound.md](sound.md); no Ghidra names changed.

`rider_finish` ends the combo, records the result, sets the finish time
if needed, updates the camera, then calls `audio_rider_finish`. The latter
returns immediately for any rider other than the sound focus for that
view. For the focused rider, it requests a level-2 crowd cheer, stops both
tumble loops (their existing 0.75-second fade), and stops the trick loop.
It then sends music cue 0x24 in game modes 2/3 when the event record's
first word is below word 0x1C and cues are allowed, clearing `+0x627C`;
otherwise, when cues are allowed, cue 10. The PA branches depend on DNF,
speech state, split-screen mode and the event record; the DJ receives the
finish outside split screen. This change leaves those existing music and
speech paths untouched.

The port now stops the focused rider's tumble and trick loops on its
`RaceEvents::finished` tick and requests crowd cheer 2 after the ordinary
rider crowd cues, before the crowd's audio-frame update. The port's one
local focus remains rider 0, as already registered. Other racers crossing
the line neither cheer for this view nor stop its loops. Crowd commands,
loop stops and music remain dispatched by their existing separate systems;
this change does not claim the game's complete cross-system call order.

Message 10 starts MAIN 102 only as it becomes shown, and stops it as it
is cleared. Its held state is distinct from the voice's presence. The
port previously inferred a start from an absent voice, so stopping it at
the finish could restart it on the next tick while letters remained.
`trick_loop_action` now tracks message edges independently. Finish's stop
wins over a start in the same tick; a held message never retries a voice.
There is no invented permanent finished-rider block: `0x29AE08` checks
the game-block flag and local-human fields, with no finish-time test.

Verification: all seven pure sound tests pass. The new regression covers a held message, finish
with both a held and a newly shown message, clearing the message, and
subsequent new-message entry. Integrated game checks are run by the
coordinating agent. No live PCSX2 comparison was performed.
