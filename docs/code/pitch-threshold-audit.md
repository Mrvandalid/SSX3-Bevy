# Pitch update threshold audit (2026-10-10)

Source: PAL `SLES_516.97`. Re-read `voice_set_pitch` (`0x2ABBA0`),
voice-record clear (`0x2AB860`) and `voice_start` (`0x2ACD08`), after
the existing catalogue in [sound.md](sound.md). No Ghidra renames.

The game setter clamps the signed requested pitch to 0–0x3FFF in SPU
4.12 units (4096 means the sample's own rate). It compares the clamped
value with the voice record's last sent pitch at `+0xB0`. Differences
through 0xFF in either direction do nothing, including leaving the cache
alone. Beyond that boundary, the cache is updated and the request goes
to the kind-1 library voice, kind-2 sequencer, or kind-3 stream dispatch;
other kinds still update the cache without sending. The unsigned
comparison of `(new - last) + 0xFF` against 0x1FE implements both signs.

The record clear sets `+0xB0` to 0x8000; `voice_start` clears its chosen
record before setting its kind and handle. Every new/reused game voice
therefore sends its first pitch, including zero, regardless of the
initial library play request. That request is independent of this cache.
The pause helper at `0x2AC7F0` also uses the game setter for pitch zero.
The port's existing fade/stop mechanics remain unchanged; new voice and
sequence controls get the sentinel when constructed, just as the cleared
game record does. The port never reuses a stopped `VoiceCtrl`: its stop
flag remains set, the decoder begins its fade once, and each new `Slot::start`
allocates a fresh `Arc<VoiceCtrl>`. Resetting an old handle's cache would
therefore alter a dying voice without implementing reuse; the new control
is the counterpart of the game's cleared record.

`ssx3_audio::snd::pitch_change` now performs the clamp and comparison;
only accepted requests update the caller's last-sent cache. Normal game
voices use `audio::Voice::send_pitch` from `Voice::hear` and world emitter
pitch callbacks. Kind-2 world sequences keep one cache shared by the
emitter's pitch callback and subsequent 3D doppler update. These are the
two world paths that previously sent every pitch request. Initial sample
play, `Audio::play_note`, world sequencer notes, and the audio sequencer
test adapter still use the raw library setter: notes do not pass through
the game voice manager's threshold. All production raw setter calls were
checked: `Slot::start` supplies the initial request, `send_pitch` dispatches
an accepted game request, and `world_sound::NoteVoices::set_pitch` is the
sequencer's direct note update. The remaining audio setter calls are tests.

The source supports the deviation register's threshold claim. Doppler
still requests its pitch after a callback, but the threshold applies to
both calls against the same cache: a nearby final request may be suppressed
and leave the callback's pitch. The prior unconditional claim that doppler
always replaces a callback pitch must be qualified accordingly.

The pure regression covers positive/negative 0xFF and 0x100 boundaries,
small changes accumulating against the last sent value, clamping before
comparison, first sends and record reuse. A game regression covers raw
library initialization, direct note updates, the independent cache and a
new control after a stop. All 63 audio-library tests and its all-target
clippy pass; integrated game checks are run by the coordinating agent.
No live PCSX2 comparison was performed.
