# Stall lean and release audit

PAL `SLES_516.97`, re-read 2026-10-10. This closes the stall lean/animation
blend clause of *Stalls and rails, open points* in `docs/deviations.md`.

- `state_stall_enter` (`0x1328B0`) sets the lean target `Rider+0x1F8`
  and animation lean target `+0x204` to zero. Their rates `+0x1F4` and
  `+0x200` come from gp−0x756C (`0x49B504`): bits `0x3D4CCCCE`, exactly
  `0.050000004`, rather than the usual `0.05` float. Existing values remain.
- `rider_smooth_values` (`0x1211F8`) advances those two values and pitch
  `+0x208` toward their respective targets once per tick, without multiplying
  their rates by time scale. The port now steps these values on the entry
  tick and during the arc/held plant. An incoming phase 1 or 2 that changes
  phase still gets this smoothing tick. Incoming phases 3–6 already execute
  `Board::ride_step`; they use its existing smoothing once.
- In `state_stall_input` (`0x132A30`), releasing phase 2, or reaching tilt
  magnitude one, chooses phase 4, 5 or 6 from the pre-release tilt, then calls
  `rider_lean` (`0x11FA10`) on the root and `rider_sync_frame`. Only afterward
  does it zero lean `+0x1F0/+0x1F4/+0x1F8`, pitch
  `+0x208/+0x20C/+0x210`, and tilt `+0x250/+0x254/+0x258`, then play the
  selected phase's animation. It does not clear animation lean
  `+0x1FC/+0x200/+0x204` or handplant balance `+0x244` here.
- The port reuses its existing root lean fold, with the pre-release plant
  tilt passed explicitly: `Board::step_states` temporarily takes the stall
  out of the board while stepping it. The fold includes the retained pitch,
  lean translation and rotation, and plant tilt before clearing the values.

Three regressions cover entry and held-plant smoothing, release rotation and
translation with retained animation lean/balance, and all four spring/drop
phases on their first and subsequent flight ticks (no double smoothing).
The isolated worktree's 198 riding unit tests and riding all-target clippy
pass. The gp word was checked
using the main checkout's executable by absolute path. The literal and
reference-trace suites are run by the coordinator after integration: their
worktree-relative extracted-data lookup would otherwise skip them.

This changes only the blend/release clause. The stall still mixes its state
and physics phases (`Stall::step` advances the arc before state input);
the root-fold arithmetic retains the port's existing quaternion implementation.
The remaining stall/rail deviation clauses are outside this patch.
