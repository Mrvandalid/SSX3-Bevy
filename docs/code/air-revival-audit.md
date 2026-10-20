# Driven air animation revival audit

PAL `SLES_516.97`, rechecked 2026-10-10. This settles the instance-snapshot
and fading-time portion of the *Anims* deviation; the phase ordering below
remains open.

`anim_start_clip` (`0x311C28`, callers confirmed with `code-calls` and
`code-refs`) constructs the new instance with controller mirror, mask,
root and playback rate (`controller+0x1C` to `instance+0x90`). With a
nonzero blend it fades older instances and removes their end marker 63.
Eligibility requires the same animation ID, mask, mirror and root.
Update kinds 0–2 additionally require the same first subclip key; other
kinds can revive after that key changes. The traversal retains the last
eligible instance, thus the oldest. Unless the caller forbids revival,
each active one of its three subclips supplies key, time and weight to
the new instance. The old instance's blend weight is copied and its
remaining fade-in is blend multiplied by the missing weight. Its rate
is not copied. The old instance is removed.

The port discarded this temporal snapshot whenever `Playing::driven`
was set. Mapped `AirPlay` IDs now retain it, and the air owner adopts
the copied first/second times and selected idle clip only after a genuine
eligible revival. Fresh starts, different placements, empty tracks and
zero-blend starts do not adopt. The existing placement-ID `0x11F`
handover remains separate: keeping the same live instance is not a revival
or an inference that arbitrary clip IDs equal source animation IDs.

`anim_kind_once_then_loop` (`0x103FF8`) identifies the first versus looping
idle clip by its actual key. On reaching the first clip's end it selects
the second clip, makes it loop and sets time zero. `AirPlay` therefore
adopts that selected key as well as time. `anim_kind_tilt` (`0x1043F8`)
scrubs subclip 0 from the rider's adjustment share and advances the
looping subclip 1; the owner adopts subclip 1's time.

Fading driven air instances formerly stayed frozen because generic
`advance` returns for driven motions. They now run the existing mapped
air update kinds independently, retaining their instance rate, including
idle transitions and looping tilt time. End-behaviour follow-ups are
suppressed because source fading removes marker 63. Kind-11 pose/weights
use the represented air adjustment share. The step constants at
`0x49AB0C`–`0x49AB2C`, including kind-12's three slots and kind-11's
`0x49AB1C`, are all bits `0x3C888889` (`0.016666668`).

`anim_swap` (`0x312840`) removes the replaced instance, starts the next
ID through normal start/revival, then restores the replaced instance's
blend weight and remaining fade-in. Revival time is adopted on this path
too; the old eligible instance's weight does not override swap's weight.

## Remaining scope and verification

The source state starts/revives before that tick's animation update at
the new instance's rate. The port advances the `AirPlay` owner within
state input before its pre-pose selection, and also selects after the
ordinary pose and post-step. Snapshot adoption at pre-pose selection can
replace an owner already advanced this tick with the fading instance's
previous-pose time; post-pose adoption uses a snapshot already advanced
at the old instance's rate. Air adjustment inputs likewise retain the
port's existing selection boundaries. Exact same-tick revival advancement
and end-callback ordering need these phases reconciled; this patch does
not replay a guessed delta or claim to settle that ordering.

The tilt's shares (2026-10-20): `state_air_input` only aims them
(`+0x290`/`+0x294`, `+0x29C`/`+0x2A0` at `0x1343B8`–`0x1343D8`) and
picks the tilt (`0x129`–`0x130`) from their values (`+0x28C`, `+0x298`
at `0x134450`, `0x13443C`) as the last tick's `rider_smooth_values`
left them; they move after the state step in every state. The port had
moved them in the air step before its pick, so a tilt crossing an
octant's edge started a tick early (det-h at 601: the game's 0x12D,
clips 136/144, then 0x12A revived from it at 602; the port's 0x12A at
601). Ported (`Rotation::step` aims, `Rotation::smooth_shares` moves). The air state's exit aims them at 0 at 1/60 a tick
(`state_air_exit`, [tricks.md](tricks.md)), so the tilt fading under the
landing eases back with them (det-h 631, 1017).

Non-air driven owners (grab, crash, rail catch/spin, press, wobble and
other tagged motions) retain their previous owner-time/frozen-fade
behaviour. Their temporal adoption and independent updates remain open.
Subclip blender snapping/floor, layer-1 instance order and part masks
are outside this change. (Since ported, 2026-10-12: each sub-clip its own blender instance,
`Skeleton::playing_instances`; layer 1 by its place on the track,
`Clips::next_layer1`; a clip without the board's part leaving its bones.)

Five new regressions cover oldest eligible revival, fresh rates, idle
loop identity, tilt second time, independent fading without end follow-ups,
fresh starts, different placements, swap weight and non-air tagged owner
compatibility. The existing placement/reset regression remains enabled.
Checks use the main extraction through absolute `SSX3_EXTRACTED`; integrated
literal and reference-trace checks are left to the coordinator.

The represented instance also takes `AirPlay::rate`, including the
prewound takeoff's explicit instance-rate write from `state_air_enter`
(`0x133128`, catalogued in `anim.md`), while controller rate remains
independent. A regression uses controller rate one and air rate two.
All 215 library tests pass with the main extraction enabled; ride
all-target clippy and `git diff --check` pass.

Since 2026-10-12 the fading crash anims (by their anim id, kinds 0 and 2) and the riding turn round and stop (anims 0x15 and 4, kind 0; records at `0x446590`) advance by the step at their instance's rate (`anim::plain_driven`); the other non-air owners' kinds read the rider and stay frozen when fading.

Since 2026-10-20 the plain driven owners take a revival as the air's do: the instance comes back with the old one's time (`Clips::revived`) and its owner takes it up after the pick (`anim::adopt_revival`: the crash's anim time, the rail catch's, a rail spin's, the wobble's, the turn round's). det-h 7144: the wobble revived at its end (0.5 s, held there as the anim update holds a clip that doesn't loop; the port had run its clock past it and started a fresh wobble at 0). Since 2026-10-21 the grabs' starts and tweaks too (`GrabAnim::revived_at`): the old instance's time, and of the grab's markers only those exactly at it (the new instance's `+0xB0` is empty, `0x313230`, and its time set, `0x313A18`, fires those at the next advance, `0x313660`), the rest as it passes them, so the grab state and the landing's rules read the revived instance's markers as the game's. The press's fading clips follow the rider's records (`Board::smooth_press_stall`), so their kinds 13–15 go on reading them as the game's.

The phase (2026-10-20): a revival in the state step's pick (`choose_in_state_step`) adopts the times the last anim update left, and this tick's update moves the instance on from them; the port's owner had been moved already in the state input, so the adopted times are moved on by the step there (`anim::pick`, `AirPlay::advance`). det-h 1671–1678: the tilt revived with its looping second clip a tick behind, now the game's. A revival in the pick after the pose adopts times this tick's update has moved already, as the game's next state step would find them.
