# Script world sound gates (2026-10-10)

Source: PAL `SLES_516.97`. Re-read `sound_world_once` (`0x2971C8`),
`sound_world_attach` (`0x297678`), and `newrace_event_record` (`0x144BC0`)
after the existing sound, backend and WorldPainter catalogues. No Ghidra
renames. Script natives 30/31 are the already-read callers; this change
does not affect the separate WorldTriggerManager's positional emitters.

Both script starts return for sound number 0. For number 102, both fetch
the selected NewRace event record and return when its first word is zero.
The getter returns `0x43D550 + selected_index * 100`. The first word is
the event ID, as [backend.md](backend.md) documents; it is neither the
event-kind byte nor the world location. ELF checks confirm ID 0 at
`0x43D550` (Snow Jam) and ID 8 at `0x43D870` (Crow's Nest). The gate
therefore excludes Snow Jam, including when the rider has entered a
different world section during that event.

The attach gate runs before checking the instance's object, stopping a
previous matching held slot, or allocating a replacement. The port now
performs the event gate before replacing a held sound as well. Other
source guards (sound blocking, instance object existence and held-slot
capacity) are not changed by this audit.

Held sound 201 separately fetches that same selected event record. ID 8
chooses a 400-m distance and reference volume 50; all other IDs choose
300 m and reference 80. A one-shot always uses 300 m and reference 80.
The executable's float words at this branch are `0x43C80000` (400) and
`0x43960000` (300). Thus the old interpretation of 8 as a location, and
the sound catalogue's phrase "state at 8", were incorrect. Location 8
alone must not grant the larger range.

`RideSounds` resolves the selected event at sound initialization using
the existing HUD lookup: the course's code from `rivals::course_code`,
`overlay::event_by_code` against the retail ELF, then the chosen record's
first word. The ID remains independent of current rider sections. The
pure `sound::world_sound` now takes that ID explicitly, rejects sound 0
and Snow Jam's 102, and selects 201's held distance by event ID.

The port has no complete NewRace interface yet. Missing ELF data or an
unmapped course remains an explicit unknown ID; sound 102 and held 201
then cannot resolve their event-dependent branches and are not started.
Ordinary sounds, and one-shot 201, still work because their branches need
no ID. No event kind or location is substituted for missing setup. A
future event-selection interface should provide its selected record ID
directly; the current ELF lookup covers the port's mapped race setup.

The pure sound regression checks IDs 0, 8 and 9; both script start kinds;
zero sound; ordinary and special distance/reference pairs; and missing
event identity. All eight pure sound tests and ride-library clippy pass.
Integrated game checks are run by the coordinating agent.
No live PCSX2 comparison was performed.

2026-10-12: the selected event is the flow's (ssx3_hud::flow's RaceInfo::event_id, set by the front end, the event change and the load); every record's first word is its index (0–22, checked in the ELF), so ide_sound.rs takes it directly. The course lookup stays only for the viewers without the flow.
