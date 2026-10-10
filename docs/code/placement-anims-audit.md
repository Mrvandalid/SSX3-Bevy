# Placement animation audit

PAL `SLES_516.97`, rechecked 2026-10-10. This replaces the *Anims* deviation's
reset/teleport crossfade and missing-empty-layer clause.

`anim_controller_reset` (`0x311778`) empties all six tracks through
`0x314390` (each instance's markers freed through `0x313930`, then instance
freed), makes every track ID `0x1B6` (none), sets mirror `+0x18` to zero,
controller playback rate `+0x1C` to one, the eight-byte field `+0x20` to
minus one, and root offset/rotation `+0x30/+0x40` to the identity transform
catalogued at `0x4FEC30`. `Clips::reset` now clears all represented tracks,
IDs, fades and pending stops, with an explicit empty layer 2. Its stored
`current` is inactive while empty; iteration, advancement and pose fallback
respect this. The next start is fresh at full weight, even when it selects
the same motion that played before the reset.

`rider_place` (`0x11D660`) calls the controller reset after clearing the
rider's smoothing records and restoring default stance. It then installs
that stance's mirror/root, starts its supplied animation ID, blends once,
calls `rider_anim_tick` with time scale one, and poses the rider immediately.
The port resets animation/pose inputs, selects the placement motion and
uses the existing pose machinery synchronously for that racer only. Ordinary
per-rider pose updates retain their existing `DT * time_scale` step.

The source controller's default-stance root rotation is represented by
`Board::pose_frame`'s stance-adjusted model frame in the port. Placement
therefore resets `Clips::root` to identity and installs the stance mirror;
adding the source's default-stance half-turn again there would double it.
This patch reuses that existing coordinate representation, without changing
pose/root arithmetic.

## Reset and teleport callers

- `state_reset_enter` (`0x12F230`) writes zero to the active layer-2
  **instance playback rate at `+0x90`**, not blend weight (`+0x94`). The
  existing instance is retained and held before the midpoint.
- `state_reset` (`0x12F398`) supplies ID `0x11F` to midpoint placement;
  its first clip is 115 (update kind 12). After the synchronous placement
  update, `rider_reset_motion` (`0x11DF18`) sets that new instance's
  playback rate `+0x90` to zero. Controller rate stays one.
- At completion, `state_reset` restores the same instance's `+0x90` to
  one before entering state 4 and air physics. It resumes in that tick's
  ordinary animation update; the handover itself selects no new animation.
  A stuck check that re-enters reset holds it again despite the historical
  `reset_over` event remaining set.
- With the placement-cleared lean/crouch/prewind, `state_fall` (`0x12F730`)
  can immediately hand over to air on its next input tick. It explicitly
  keeps ID `0x11F` if that ID already plays. A narrow placement-ID marker
  lets the port's `AirPlay` adopt this existing instance's time, preventing
  an identical-ID restart/crossfade. Replacements clear that marker.
- `rider_teleport` (`0x123210`) supplies ID 5, the riding blend, to
  `rider_place`. The port now clears tracks and selects that blend immediately.

The extra placement animation update is source-backed: `rider_anim_tick`
(`0x11EB60`) invokes `anim_controller_tick` (`0x3120E8`). Its dispatcher
`0x1036A0`, through kind-12 wrapper `0x1045B8`, calls
`anim_kind_once_then_loop` (`0x103FF8`). The time-scale-one argument is
multiplied by gp slots at `0x49AB0C/0x49AB10/0x49AB14`, all verified as
bits `0x3C888889` (`0.016666668`). Placement therefore advances one unscaled
tick before posing, then the reset caller holds the instance.

Four regressions cover empty/reset controller records and a fresh same-clip
start, placement pose inputs/mirror/root/rate, reset midpoint/blocked
completion/completion/identical-ID handover (including real-bank time), and
teleport's fresh riding motion without old overlays or fades. The isolated
207 riding unit tests and all-target riding clippy pass. The coordinator
runs actual literals, reference traces and game checks after integration.
No trace baseline has been accepted in this worktree.
